fn ts(seconds: i64) -> time::OffsetDateTime {
    match time::OffsetDateTime::from_unix_timestamp(1_700_000_000 + seconds) {
        Ok(instant) => instant,
        Err(error) => unreachable!("valid unix timestamp in test: {error}"),
    }
}

fn unit(name: &str) -> scheduler::CapacityUnitId {
    match scheduler::CapacityUnitId::new(name) {
        Ok(id) => id,
        Err(error) => unreachable!("valid unit id in test: {error}"),
    }
}

fn window(start_sec: i64, end_sec: i64) -> scheduler::TimeWindow {
    match scheduler::TimeWindow::new(ts(start_sec), ts(end_sec)) {
        Ok(window) => window,
        Err(error) => unreachable!("valid window in test: {error}"),
    }
}

fn slot(
    id: i64,
    unit_name: &str,
    project_id: i64,
    kind: scheduler::TestKind,
    start_sec: i64,
    end_sec: i64,
    status: scheduler::SlotStatus,
) -> scheduler::BookedSlot {
    scheduler::BookedSlot {
        id: scheduler::SlotId::new(id),
        capacity_unit_id: unit(unit_name),
        project_id: scheduler::ProjectId::new(project_id),
        kind,
        window: window(start_sec, end_sec),
        status,
    }
}

#[test]
fn capacity_unit_id_validation_and_serde() {
    for valid in ["a", "0", "homelab-2-slot-1", "worker_01", &"a".repeat(64)] {
        let parsed = scheduler::CapacityUnitId::new(valid).unwrap();
        assert_eq!(parsed.as_str(), valid);
        let json = serde_json::to_string(&parsed).unwrap();
        let back: scheduler::CapacityUnitId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, parsed);
    }

    assert_eq!(scheduler::CapacityUnitId::new(""), Err(scheduler::CapacityUnitIdError::Empty));
    assert_eq!(
        scheduler::CapacityUnitId::new("a".repeat(65)),
        Err(scheduler::CapacityUnitIdError::TooLong)
    );
    for invalid in ["-a", "a-", "_a", "a_", "Upper", "with space", "a/b", "a\0b"] {
        assert_eq!(
            scheduler::CapacityUnitId::new(invalid),
            Err(scheduler::CapacityUnitIdError::InvalidFormat),
            "expected invalid format for {invalid:?}"
        );
        let json = serde_json::to_string(invalid).unwrap();
        assert!(serde_json::from_str::<scheduler::CapacityUnitId>(&json).is_err());
    }
}

#[test]
fn capacity_unit_bounds_and_serde() {
    let valid = scheduler::CapacityUnit::new(unit("homelab-1"), 4_000, 8_192).unwrap();
    assert_eq!(valid.id().as_str(), "homelab-1");
    assert_eq!(valid.cpu_millicores(), 4_000);
    assert_eq!(valid.memory_mib(), 8_192);

    let json = serde_json::to_string(&valid).unwrap();
    let back: scheduler::CapacityUnit = serde_json::from_str(&json).unwrap();
    assert_eq!(back, valid);

    assert_eq!(
        scheduler::CapacityUnit::new(unit("homelab-1"), 0, 1_024),
        Err(scheduler::CapacityUnitError::CpuMillicoresOutOfBounds)
    );
    assert_eq!(
        scheduler::CapacityUnit::new(unit("homelab-1"), scheduler::CPU_MILLICORES_MAX + 1, 1_024,),
        Err(scheduler::CapacityUnitError::CpuMillicoresOutOfBounds)
    );
    assert_eq!(
        scheduler::CapacityUnit::new(unit("homelab-1"), 1_000, 0),
        Err(scheduler::CapacityUnitError::MemoryMibOutOfBounds)
    );
    assert_eq!(
        scheduler::CapacityUnit::new(unit("homelab-1"), 1_000, scheduler::MEMORY_MIB_MAX + 1),
        Err(scheduler::CapacityUnitError::MemoryMibOutOfBounds)
    );

    let bad_json = r#"{"id":"homelab-1","cpu_millicores":0,"memory_mib":1024}"#;
    assert!(serde_json::from_str::<scheduler::CapacityUnit>(bad_json).is_err());
}

#[test]
fn time_window_validation_boundaries_and_serde() {
    assert_eq!(
        scheduler::TimeWindow::new(ts(100), ts(100)),
        Err(scheduler::TimeWindowError::NonPositiveDuration)
    );
    assert_eq!(
        scheduler::TimeWindow::new(ts(101), ts(100)),
        Err(scheduler::TimeWindowError::NonPositiveDuration)
    );
    let max_secs = scheduler::MAX_WINDOW_DURATION.whole_seconds();
    assert!(scheduler::TimeWindow::new(ts(0), ts(max_secs)).is_ok());
    assert_eq!(
        scheduler::TimeWindow::new(ts(0), ts(max_secs + 1)),
        Err(scheduler::TimeWindowError::ExceedsMaxDuration)
    );

    let w = window(100, 200);
    assert_eq!(w.duration_seconds(), 100);
    assert!(!w.contains(ts(99)));
    assert!(w.contains(ts(100)));
    assert!(w.contains(ts(199)));
    assert!(!w.contains(ts(200)));

    assert_eq!(w.remaining_seconds_at(ts(50)), 100);
    assert_eq!(w.remaining_seconds_at(ts(100)), 100);
    assert_eq!(w.remaining_seconds_at(ts(140)), 60);
    assert_eq!(w.remaining_seconds_at(ts(200)), 0);
    assert_eq!(w.remaining_seconds_at(ts(250)), 0);

    assert_eq!(w.graceful_stop_at(time::Duration::seconds(30)), ts(170));
    assert_eq!(w.graceful_stop_at(time::Duration::ZERO), ts(200));
    assert_eq!(w.graceful_stop_at(time::Duration::seconds(-10)), ts(200));
    assert_eq!(w.graceful_stop_at(time::Duration::seconds(500)), ts(100));

    let adjacent = window(200, 300);
    assert!(!w.overlaps(adjacent));
    assert!(!adjacent.overlaps(w));

    let overlapping = window(199, 250);
    assert!(w.overlaps(overlapping));
    assert!(overlapping.overlaps(w));

    let offset_start = ts(100).to_offset(time::UtcOffset::from_hms(3, 0, 0).unwrap());
    let offset_end = ts(200).to_offset(time::UtcOffset::from_hms(-2, 0, 0).unwrap());
    let offset_window = scheduler::TimeWindow::new(offset_start, offset_end).unwrap();
    assert!(offset_window.overlaps(w));
    assert_eq!(offset_window.duration_seconds(), 100);

    let json = serde_json::to_string(&w).unwrap();
    let back: scheduler::TimeWindow = serde_json::from_str(&json).unwrap();
    assert_eq!(back, w);
}

#[test]
fn run_state_and_target_state_transitions() {
    assert_eq!(
        scheduler::RunState::Scheduled
            .transition(scheduler::RunState::Running, scheduler::TestKind::Fuzz),
        Ok(scheduler::RunState::Running)
    );
    assert_eq!(
        scheduler::RunState::Running
            .transition(scheduler::RunState::Stopping, scheduler::TestKind::Mutation),
        Ok(scheduler::RunState::Stopping)
    );
    assert_eq!(
        scheduler::RunState::Stopping
            .transition(scheduler::RunState::Incomplete, scheduler::TestKind::Mutation),
        Ok(scheduler::RunState::Incomplete)
    );
    assert!(
        scheduler::RunState::Stopping
            .transition(scheduler::RunState::Incomplete, scheduler::TestKind::Fuzz)
            .is_err()
    );
    assert_eq!(
        scheduler::RunState::Running
            .transition(scheduler::RunState::Crashed, scheduler::TestKind::Fuzz),
        Ok(scheduler::RunState::Crashed)
    );
    assert!(
        scheduler::RunState::Running
            .transition(scheduler::RunState::Crashed, scheduler::TestKind::Mutation)
            .is_err()
    );
    for terminal in [
        scheduler::RunState::Completed,
        scheduler::RunState::Crashed,
        scheduler::RunState::Incomplete,
        scheduler::RunState::Preempted,
        scheduler::RunState::Failed,
    ] {
        assert!(terminal.is_terminal());
        assert!(!terminal.is_active());
        assert!(
            terminal.transition(scheduler::RunState::Running, scheduler::TestKind::Fuzz).is_err()
        );
    }

    assert_eq!(
        scheduler::TargetState::Pending.transition(scheduler::TargetState::Running),
        Ok(scheduler::TargetState::Running)
    );
    assert_eq!(
        scheduler::TargetState::Pending.transition(scheduler::TargetState::Skipped),
        Ok(scheduler::TargetState::Skipped)
    );
    assert_eq!(
        scheduler::TargetState::Running.transition(scheduler::TargetState::Crashed),
        Ok(scheduler::TargetState::Crashed)
    );
    assert_eq!(
        scheduler::TargetState::Running.transition(scheduler::TargetState::Preempted),
        Ok(scheduler::TargetState::Preempted)
    );
    assert!(scheduler::TargetState::Crashed.transition(scheduler::TargetState::Running).is_err());
}

#[test]
fn mutation_progress_bounds_and_overrun_state() {
    let partial = scheduler::MutationProgress::new(12, 50).unwrap();
    assert_eq!(partial.tested(), 12);
    assert_eq!(partial.total(), 50);
    assert_eq!(partial.remaining(), 38);
    assert!(!partial.is_complete());
    assert_eq!(partial.terminal_state_on_slot_end(), scheduler::RunState::Incomplete);

    let done = scheduler::MutationProgress::new(50, 50).unwrap();
    assert!(done.is_complete());
    assert_eq!(done.remaining(), 0);
    assert_eq!(done.terminal_state_on_slot_end(), scheduler::RunState::Completed);

    assert_eq!(
        scheduler::MutationProgress::new(51, 50),
        Err(scheduler::MutationProgressError { tested: 51, total: 50 })
    );
    assert!(
        serde_json::from_str::<scheduler::MutationProgress>(r#"{"tested":5,"total":4}"#).is_err()
    );
}

#[test]
fn can_book_enforces_half_open_exclusivity_and_determinism() {
    let s1 = slot(
        1,
        "unit-a",
        10,
        scheduler::TestKind::Fuzz,
        100,
        200,
        scheduler::SlotStatus::Scheduled,
    );
    let s2 = slot(
        2,
        "unit-a",
        10,
        scheduler::TestKind::Fuzz,
        200,
        300,
        scheduler::SlotStatus::Scheduled,
    );
    let cancelled = slot(
        3,
        "unit-a",
        11,
        scheduler::TestKind::Mutation,
        150,
        250,
        scheduler::SlotStatus::Cancelled,
    );
    let other_unit =
        slot(4, "unit-b", 12, scheduler::TestKind::Fuzz, 100, 300, scheduler::SlotStatus::Active);

    let existing = vec![s2.clone(), cancelled.clone(), other_unit.clone(), s1.clone()];

    let adjacent_after = slot(
        5,
        "unit-a",
        10,
        scheduler::TestKind::Mutation,
        300,
        400,
        scheduler::SlotStatus::Scheduled,
    );
    assert_eq!(scheduler::can_book(&existing, &adjacent_after), Ok(()));

    let adjacent_before =
        slot(6, "unit-a", 10, scheduler::TestKind::Fuzz, 0, 100, scheduler::SlotStatus::Scheduled);
    assert_eq!(scheduler::can_book(&existing, &adjacent_before), Ok(()));

    let different_unit = slot(
        7,
        "unit-c",
        10,
        scheduler::TestKind::Fuzz,
        100,
        300,
        scheduler::SlotStatus::Scheduled,
    );
    assert_eq!(scheduler::can_book(&existing, &different_unit), Ok(()));

    let over_cancelled_only = slot(
        8,
        "unit-a",
        10,
        scheduler::TestKind::Fuzz,
        150,
        250,
        scheduler::SlotStatus::Scheduled,
    );
    assert_eq!(scheduler::can_book(&[cancelled], &over_cancelled_only), Ok(()));

    let overlaps_both = slot(
        9,
        "unit-a",
        10,
        scheduler::TestKind::Fuzz,
        150,
        250,
        scheduler::SlotStatus::Scheduled,
    );
    let forward = scheduler::can_book(&existing, &overlaps_both).unwrap_err();
    let mut reversed = existing;
    reversed.reverse();
    let backward = scheduler::can_book(&reversed, &overlaps_both).unwrap_err();
    assert_eq!(forward, backward);
    assert_eq!(forward.conflicting_slot_id, scheduler::SlotId::new(1));
    assert_eq!(forward.conflicting_window, window(100, 200));

    let completed = slot(
        10,
        "unit-a",
        10,
        scheduler::TestKind::Fuzz,
        400,
        500,
        scheduler::SlotStatus::Completed,
    );
    let over_completed = slot(
        11,
        "unit-a",
        10,
        scheduler::TestKind::Fuzz,
        450,
        550,
        scheduler::SlotStatus::Scheduled,
    );
    assert!(scheduler::can_book(&[completed], &over_completed).is_err());
}

#[test]
fn slots_in_window_and_peak_utilization() {
    let slots = vec![
        slot(1, "unit-a", 1, scheduler::TestKind::Fuzz, 100, 200, scheduler::SlotStatus::Scheduled),
        slot(2, "unit-a", 1, scheduler::TestKind::Fuzz, 200, 300, scheduler::SlotStatus::Scheduled),
        slot(
            3,
            "unit-b",
            2,
            scheduler::TestKind::Mutation,
            150,
            250,
            scheduler::SlotStatus::Active,
        ),
        slot(4, "unit-c", 3, scheduler::TestKind::Fuzz, 150, 250, scheduler::SlotStatus::Cancelled),
        slot(5, "unit-c", 3, scheduler::TestKind::Fuzz, 400, 500, scheduler::SlotStatus::Scheduled),
    ];

    let query = window(100, 300);
    let visible = scheduler::slots_in_window(&slots, query);
    let ids: Vec<scheduler::SlotId> = visible.iter().map(|s| s.id).collect();
    assert_eq!(
        ids,
        vec![scheduler::SlotId::new(1), scheduler::SlotId::new(3), scheduler::SlotId::new(2),]
    );
    assert_eq!(scheduler::peak_occupied_units(&slots, query), 2);
    assert_eq!(scheduler::peak_occupied_units(&slots, window(100, 150)), 1);
    assert_eq!(scheduler::peak_occupied_units(&slots, window(300, 400)), 0);
}

#[test]
fn allocate_fuzz_slices_and_early_crash_redistribution() {
    assert_eq!(scheduler::allocate_fuzz_slices(300, &[]), Vec::new());

    let t1 = scheduler::TargetId::new(1);
    let t2 = scheduler::TargetId::new(2);
    let t3 = scheduler::TargetId::new(3);
    let t4 = scheduler::TargetId::new(4);

    assert_eq!(
        scheduler::allocate_fuzz_slices(300, &[t3, t1, t2]),
        vec![(t1, 100), (t2, 100), (t3, 100)]
    );
    assert_eq!(scheduler::allocate_fuzz_slices(10, &[t3, t1, t2]), vec![(t1, 4), (t2, 3), (t3, 3)]);
    assert_eq!(
        scheduler::allocate_fuzz_slices(2, &[t4, t2, t1, t3]),
        vec![(t1, 1), (t2, 1), (t3, 0), (t4, 0)]
    );
    assert_eq!(scheduler::allocate_fuzz_slices(0, &[t1, t2]), vec![(t1, 0), (t2, 0)]);
    assert_eq!(scheduler::allocate_fuzz_slices(100, &[t1, t1, t2]), vec![(t1, 50), (t2, 50)]);

    let progress = vec![
        scheduler::FuzzTargetProgress {
            target_id: t1,
            state: scheduler::TargetState::Running,
            elapsed_seconds: 25,
        },
        scheduler::FuzzTargetProgress {
            target_id: t2,
            state: scheduler::TargetState::Pending,
            elapsed_seconds: 0,
        },
        scheduler::FuzzTargetProgress {
            target_id: t3,
            state: scheduler::TargetState::Pending,
            elapsed_seconds: 0,
        },
    ];
    let after_t1_crash = scheduler::redistribute_after_crash(300, &progress, t1);
    assert_eq!(after_t1_crash, vec![(t2, 138), (t3, 137)]);

    let progress_2 = vec![
        scheduler::FuzzTargetProgress {
            target_id: t1,
            state: scheduler::TargetState::Crashed,
            elapsed_seconds: 25,
        },
        scheduler::FuzzTargetProgress {
            target_id: t2,
            state: scheduler::TargetState::Running,
            elapsed_seconds: 40,
        },
        scheduler::FuzzTargetProgress {
            target_id: t3,
            state: scheduler::TargetState::Pending,
            elapsed_seconds: 0,
        },
    ];
    assert_eq!(scheduler::redistribute_after_crash(300, &progress_2, t2), vec![(t3, 235)]);

    let preempted = scheduler::finalize_fuzz_targets_on_preemption(&progress_2);
    assert_eq!(
        preempted,
        vec![
            scheduler::FuzzTargetProgress {
                target_id: t1,
                state: scheduler::TargetState::Crashed,
                elapsed_seconds: 25,
            },
            scheduler::FuzzTargetProgress {
                target_id: t2,
                state: scheduler::TargetState::Preempted,
                elapsed_seconds: 40,
            },
            scheduler::FuzzTargetProgress {
                target_id: t3,
                state: scheduler::TargetState::Skipped,
                elapsed_seconds: 0,
            },
        ]
    );
    let states: Vec<scheduler::TargetState> = preempted.iter().map(|t| t.state).collect();
    assert_eq!(scheduler::resolve_fuzz_run_state(&states, true), scheduler::RunState::Preempted);
    assert_eq!(scheduler::resolve_fuzz_run_state(&states, false), scheduler::RunState::Crashed);
    assert_eq!(
        scheduler::resolve_fuzz_run_state(
            &[scheduler::TargetState::Crashed, scheduler::TargetState::Failed],
            false
        ),
        scheduler::RunState::Failed
    );
    assert_eq!(
        scheduler::resolve_fuzz_run_state(
            &[scheduler::TargetState::Completed, scheduler::TargetState::Completed],
            false
        ),
        scheduler::RunState::Completed
    );
}

#[test]
fn plan_tick_full_lifecycle_and_adjacent_slot_handoff() {
    let grace = time::Duration::seconds(60);
    let s1 = slot(
        1,
        "unit-a",
        10,
        scheduler::TestKind::Mutation,
        1000,
        2000,
        scheduler::SlotStatus::Scheduled,
    );
    let s2 = slot(
        2,
        "unit-a",
        11,
        scheduler::TestKind::Fuzz,
        2000,
        3000,
        scheduler::SlotStatus::Scheduled,
    );
    let booked = vec![s1.clone(), s2.clone()];

    assert_eq!(scheduler::plan_tick(ts(999), grace, &booked, &[]), Vec::new());

    assert_eq!(
        scheduler::plan_tick(ts(1000), grace, &booked, &[]),
        vec![scheduler::ScheduleAction::StartSlot(scheduler::SlotId::new(1))]
    );

    let mut run1 = scheduler::ActiveRun {
        id: scheduler::RunId::new(100),
        slot_id: Some(s1.id),
        capacity_unit_id: unit("unit-a"),
        project_id: s1.project_id,
        kind: s1.kind,
        state: scheduler::RunState::Running,
        window: s1.window,
        stopping_at: None,
        preemption_requested: false,
    };
    let booked_after_start = vec![
        slot(
            1,
            "unit-a",
            10,
            scheduler::TestKind::Mutation,
            1000,
            2000,
            scheduler::SlotStatus::Active,
        ),
        s2,
    ];

    assert_eq!(
        scheduler::plan_tick(ts(1939), grace, &booked_after_start, std::slice::from_ref(&run1)),
        Vec::new()
    );

    assert_eq!(
        scheduler::plan_tick(ts(1940), grace, &booked_after_start, std::slice::from_ref(&run1)),
        vec![scheduler::ScheduleAction::RequestGracefulStop {
            run_id: run1.id,
            reason: scheduler::StopReason::SlotEnding,
        }]
    );

    run1.state = run1.state.transition(scheduler::RunState::Stopping, run1.kind).unwrap();
    run1.stopping_at = Some(ts(1940));

    assert_eq!(
        scheduler::plan_tick(ts(1999), grace, &booked_after_start, std::slice::from_ref(&run1)),
        Vec::new()
    );

    assert_eq!(
        scheduler::plan_tick(ts(2000), grace, &booked_after_start, std::slice::from_ref(&run1)),
        vec![scheduler::ScheduleAction::ForceKill {
            run_id: run1.id,
            reason: scheduler::StopReason::SlotEnded,
        }]
    );

    run1.state = run1.state.transition(scheduler::RunState::Incomplete, run1.kind).unwrap();
    assert_eq!(
        scheduler::plan_tick(ts(2000), grace, &booked_after_start, &[run1]),
        vec![scheduler::ScheduleAction::StartSlot(scheduler::SlotId::new(2))]
    );
}

#[test]
fn plan_tick_manual_preemption_respects_grace_and_slot_end() {
    let grace = time::Duration::seconds(60);
    let mut run = scheduler::ActiveRun {
        id: scheduler::RunId::new(7),
        slot_id: Some(scheduler::SlotId::new(1)),
        capacity_unit_id: unit("unit-a"),
        project_id: scheduler::ProjectId::new(1),
        kind: scheduler::TestKind::Fuzz,
        state: scheduler::RunState::Running,
        window: window(1000, 5000),
        stopping_at: None,
        preemption_requested: true,
    };

    assert_eq!(
        scheduler::plan_tick(ts(1500), grace, &[], std::slice::from_ref(&run)),
        vec![scheduler::ScheduleAction::RequestGracefulStop {
            run_id: run.id,
            reason: scheduler::StopReason::ManualPreemption,
        }]
    );

    run.state = scheduler::RunState::Stopping;
    run.stopping_at = Some(ts(1500));

    assert_eq!(scheduler::plan_tick(ts(1559), grace, &[], std::slice::from_ref(&run)), Vec::new());
    assert_eq!(
        scheduler::plan_tick(ts(1560), grace, &[], std::slice::from_ref(&run)),
        vec![scheduler::ScheduleAction::ForceKill {
            run_id: run.id,
            reason: scheduler::StopReason::ManualPreemption,
        }]
    );

    run.stopping_at = Some(ts(4980));
    assert_eq!(
        scheduler::plan_tick(ts(5000), grace, &[], &[run]),
        vec![scheduler::ScheduleAction::ForceKill {
            run_id: scheduler::RunId::new(7),
            reason: scheduler::StopReason::SlotEnded,
        }]
    );
}

#[test]
fn plan_tick_with_idle_starts_trims_and_preempts_for_booked_slots() {
    let grace = time::Duration::seconds(60);
    let booked_later = slot(
        2,
        "unit-a",
        99,
        scheduler::TestKind::Mutation,
        2000,
        3000,
        scheduler::SlotStatus::Scheduled,
    );
    let idle_low = scheduler::IdleCandidate {
        capacity_unit_id: unit("unit-a"),
        project_id: scheduler::ProjectId::new(1),
        window: window(1000, 4000),
        priority: 1,
    };
    let idle_high = scheduler::IdleCandidate {
        capacity_unit_id: unit("unit-a"),
        project_id: scheduler::ProjectId::new(2),
        window: window(1000, 4000),
        priority: 10,
    };

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(1000),
            grace,
            std::slice::from_ref(&booked_later),
            &[],
            &[idle_low.clone(), idle_high.clone()],
        ),
        vec![scheduler::ScheduleAction::StartIdle {
            capacity_unit_id: unit("unit-a"),
            project_id: scheduler::ProjectId::new(2),
            window: window(1000, 2000),
        }]
    );

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(1940),
            grace,
            std::slice::from_ref(&booked_later),
            &[],
            &[idle_low, idle_high],
        ),
        Vec::new()
    );

    let mut idle_run = scheduler::ActiveRun {
        id: scheduler::RunId::new(50),
        slot_id: None,
        capacity_unit_id: unit("unit-a"),
        project_id: scheduler::ProjectId::new(2),
        kind: scheduler::TestKind::Fuzz,
        state: scheduler::RunState::Running,
        window: window(1000, 4000),
        stopping_at: None,
        preemption_requested: false,
    };

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(1939),
            grace,
            std::slice::from_ref(&booked_later),
            std::slice::from_ref(&idle_run),
            &[],
        ),
        Vec::new()
    );

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(1940),
            grace,
            std::slice::from_ref(&booked_later),
            std::slice::from_ref(&idle_run),
            &[],
        ),
        vec![scheduler::ScheduleAction::RequestGracefulStop {
            run_id: idle_run.id,
            reason: scheduler::StopReason::BookedSlotPreemption,
        }]
    );

    idle_run.state = scheduler::RunState::Stopping;
    idle_run.stopping_at = Some(ts(1940));

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(2000),
            grace,
            std::slice::from_ref(&booked_later),
            std::slice::from_ref(&idle_run),
            &[],
        ),
        vec![scheduler::ScheduleAction::ForceKill {
            run_id: idle_run.id,
            reason: scheduler::StopReason::BookedSlotPreemption,
        }]
    );

    idle_run.state = scheduler::RunState::Preempted;
    assert_eq!(
        scheduler::plan_tick_with_idle(ts(2000), grace, &[booked_later], &[idle_run], &[]),
        vec![scheduler::ScheduleAction::StartSlot(scheduler::SlotId::new(2))]
    );
}
