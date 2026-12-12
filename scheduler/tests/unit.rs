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

fn grace(seconds: u32) -> scheduler::GracePeriod {
    match scheduler::GracePeriod::from_seconds(seconds) {
        Ok(period) => period,
        Err(error) => unreachable!("valid grace period in test: {error}"),
    }
}

fn candidate(unit_name: &str, start_sec: i64, end_sec: i64) -> scheduler::BookingCandidate {
    scheduler::BookingCandidate::new(unit(unit_name), window(start_sec, end_sec))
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
        assert_eq!(parsed.to_string(), valid);
        assert_eq!(parsed.clone().into_string(), valid);
        let json = serde_json::to_string(&parsed).unwrap();
        let back: scheduler::CapacityUnitId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, parsed);
    }

    assert_eq!(scheduler::CapacityUnitId::new(""), Err(scheduler::CapacityUnitIdError::Empty));
    assert_eq!(
        scheduler::CapacityUnitId::new("a".repeat(scheduler::CAPACITY_UNIT_ID_BYTES_MAX + 1)),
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
fn grace_period_validation_and_serde() {
    assert!(scheduler::GracePeriod::ZERO.is_zero());
    assert_eq!(scheduler::GracePeriod::ZERO.as_duration(), time::Duration::ZERO);
    assert_eq!(
        scheduler::GracePeriod::new(time::Duration::seconds(-1)),
        Err(scheduler::GracePeriodError::Negative)
    );
    assert_eq!(
        scheduler::GracePeriod::new(scheduler::GRACE_PERIOD_MAX + time::Duration::seconds(1)),
        Err(scheduler::GracePeriodError::ExceedsMaxDuration)
    );

    let valid = grace(60);
    assert!(!valid.is_zero());
    let json = serde_json::to_string(&valid).unwrap();
    let back: scheduler::GracePeriod = serde_json::from_str(&json).unwrap();
    assert_eq!(back, valid);

    let negative_json = serde_json::to_string(&time::Duration::seconds(-5)).unwrap();
    assert!(serde_json::from_str::<scheduler::GracePeriod>(&negative_json).is_err());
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
    let max_secs = scheduler::WINDOW_DURATION_MAX.whole_seconds();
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

    assert_eq!(w.graceful_stop_at(grace(30)), ts(170));
    assert_eq!(w.graceful_stop_at(scheduler::GracePeriod::ZERO), ts(200));
    assert_eq!(w.graceful_stop_at(grace(500)), ts(100));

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
fn slot_run_and_target_state_transitions() {
    assert_eq!(
        scheduler::SlotStatus::Scheduled.transition(scheduler::SlotStatus::Active),
        Ok(scheduler::SlotStatus::Active)
    );
    assert_eq!(
        scheduler::SlotStatus::Scheduled.transition(scheduler::SlotStatus::Cancelled),
        Ok(scheduler::SlotStatus::Cancelled)
    );
    assert_eq!(
        scheduler::SlotStatus::Active.transition(scheduler::SlotStatus::Completed),
        Ok(scheduler::SlotStatus::Completed)
    );
    assert_eq!(
        scheduler::SlotStatus::Active.transition(scheduler::SlotStatus::Cancelled),
        Ok(scheduler::SlotStatus::Cancelled)
    );
    assert!(scheduler::SlotStatus::Completed.transition(scheduler::SlotStatus::Active).is_err());
    assert!(scheduler::SlotStatus::Cancelled.transition(scheduler::SlotStatus::Scheduled).is_err());
    for non_terminal in [scheduler::SlotStatus::Scheduled, scheduler::SlotStatus::Active] {
        assert!(!non_terminal.is_terminal());
    }
    for terminal in [scheduler::SlotStatus::Completed, scheduler::SlotStatus::Cancelled] {
        assert!(terminal.is_terminal());
    }

    assert_eq!(
        scheduler::RunState::Scheduled
            .transition(scheduler::RunState::Running, scheduler::TestKind::Fuzz),
        Ok(scheduler::RunState::Running)
    );
    assert_eq!(
        scheduler::RunState::Scheduled
            .transition(scheduler::RunState::Stopping, scheduler::TestKind::Fuzz),
        Ok(scheduler::RunState::Stopping)
    );
    assert_eq!(
        scheduler::RunState::Running
            .transition(scheduler::RunState::Stopping, scheduler::TestKind::Mutation),
        Ok(scheduler::RunState::Stopping)
    );
    assert_eq!(
        scheduler::RunState::Running
            .transition(scheduler::RunState::Incomplete, scheduler::TestKind::Mutation),
        Ok(scheduler::RunState::Incomplete)
    );
    assert!(
        scheduler::RunState::Running
            .transition(scheduler::RunState::Incomplete, scheduler::TestKind::Fuzz)
            .is_err()
    );
    assert_eq!(
        scheduler::RunState::Running
            .transition(scheduler::RunState::Preempted, scheduler::TestKind::Fuzz),
        Ok(scheduler::RunState::Preempted)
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
    for active in [
        scheduler::RunState::Scheduled,
        scheduler::RunState::Running,
        scheduler::RunState::Stopping,
    ] {
        assert!(active.is_active());
        assert!(!active.is_terminal());
    }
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

    assert_eq!(scheduler::can_book(&existing, &candidate("unit-a", 300, 400)), Ok(()));
    assert_eq!(scheduler::can_book(&existing, &candidate("unit-a", 0, 100)), Ok(()));
    assert_eq!(scheduler::can_book(&existing, &candidate("unit-c", 100, 300)), Ok(()));
    assert_eq!(scheduler::can_book(&[cancelled], &candidate("unit-a", 150, 250)), Ok(()));

    let overlaps_both = candidate("unit-a", 150, 250);
    let forward = scheduler::can_book(&existing, &overlaps_both).unwrap_err();
    let mut reversed = existing;
    reversed.reverse();
    let backward = scheduler::can_book(&reversed, &overlaps_both).unwrap_err();
    assert_eq!(forward, backward);
    assert_eq!(forward.conflicting_slot_id, scheduler::SlotId::new(1));
    assert_eq!(forward.conflicting_window, window(100, 200));
    assert_eq!(forward.to_string(), "capacity unit unit-a is already booked by slot 1");

    let completed = slot(
        10,
        "unit-a",
        10,
        scheduler::TestKind::Fuzz,
        400,
        500,
        scheduler::SlotStatus::Completed,
    );
    assert!(scheduler::can_book(&[completed], &candidate("unit-a", 450, 550)).is_err());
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
    assert_eq!(
        scheduler::reallocate_remaining_fuzz_slices(201, &progress_2),
        vec![(t2, 101), (t3, 100)]
    );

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
    let preempted_states: Vec<scheduler::TargetState> = preempted.iter().map(|t| t.state).collect();
    assert_eq!(
        scheduler::resolve_fuzz_run_state(&preempted_states, true),
        scheduler::RunState::Preempted
    );
    assert_eq!(
        scheduler::resolve_fuzz_run_state(&preempted_states, false),
        scheduler::RunState::Preempted
    );
    assert_eq!(
        scheduler::resolve_fuzz_run_state(
            &[scheduler::TargetState::Crashed, scheduler::TargetState::Completed],
            false
        ),
        scheduler::RunState::Crashed
    );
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
#[should_panic(expected = "state.is_terminal()")]
fn resolve_fuzz_run_state_rejects_non_terminal_targets_when_not_preempted() {
    let _ = scheduler::resolve_fuzz_run_state(
        &[scheduler::TargetState::Completed, scheduler::TargetState::Running],
        false,
    );
}

#[test]
fn plan_tick_full_lifecycle_and_adjacent_slot_handoff() {
    let grace_period = grace(60);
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

    assert_eq!(scheduler::plan_tick(ts(999), grace_period, &booked, &[]), Vec::new());

    assert_eq!(
        scheduler::plan_tick(ts(1000), grace_period, &booked, &[]),
        vec![scheduler::ScheduleAction::StartSlot(scheduler::SlotId::new(1))]
    );

    let mut run1 = scheduler::ActiveRun {
        id: scheduler::RunId::new(100),
        origin: scheduler::RunOrigin::Booked { slot_id: s1.id, kind: s1.kind },
        capacity_unit_id: unit("unit-a"),
        project_id: s1.project_id,
        state: scheduler::ActiveRunState::Running { preemption_requested: false },
        window: s1.window,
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
        scheduler::plan_tick(
            ts(1939),
            grace_period,
            &booked_after_start,
            std::slice::from_ref(&run1)
        ),
        Vec::new()
    );

    assert_eq!(
        scheduler::plan_tick(
            ts(1940),
            grace_period,
            &booked_after_start,
            std::slice::from_ref(&run1)
        ),
        vec![scheduler::ScheduleAction::RequestGracefulStop {
            run_id: run1.id,
            reason: scheduler::StopReason::SlotEnding,
        }]
    );

    assert!(run1.run_state().transition(scheduler::RunState::Stopping, run1.kind()).is_ok());
    run1.state = scheduler::ActiveRunState::Stopping {
        started_at: ts(1940),
        reason: scheduler::StopReason::SlotEnding,
    };

    assert_eq!(
        scheduler::plan_tick(
            ts(1999),
            grace_period,
            &booked_after_start,
            std::slice::from_ref(&run1)
        ),
        Vec::new()
    );

    assert_eq!(
        scheduler::plan_tick(
            ts(2000),
            grace_period,
            &booked_after_start,
            std::slice::from_ref(&run1)
        ),
        vec![scheduler::ScheduleAction::ForceKill {
            run_id: run1.id,
            reason: scheduler::StopReason::SlotEnded,
        }]
    );

    assert!(run1.run_state().transition(scheduler::RunState::Incomplete, run1.kind()).is_ok());
    assert_eq!(
        scheduler::plan_tick(ts(2000), grace_period, &booked_after_start, &[]),
        vec![scheduler::ScheduleAction::StartSlot(scheduler::SlotId::new(2))]
    );

    let overlapping_earlier = slot(
        20,
        "unit-a",
        10,
        scheduler::TestKind::Fuzz,
        1000,
        2000,
        scheduler::SlotStatus::Scheduled,
    );
    let overlapping_later = slot(
        21,
        "unit-a",
        11,
        scheduler::TestKind::Fuzz,
        1000,
        2500,
        scheduler::SlotStatus::Scheduled,
    );
    assert_eq!(
        scheduler::plan_tick(
            ts(1500),
            grace_period,
            &[overlapping_later.clone(), overlapping_earlier.clone()],
            &[],
        ),
        vec![scheduler::ScheduleAction::StartSlot(scheduler::SlotId::new(20))]
    );
    assert_eq!(
        scheduler::plan_tick(
            ts(1500),
            grace_period,
            &[overlapping_earlier, overlapping_later],
            &[],
        ),
        vec![scheduler::ScheduleAction::StartSlot(scheduler::SlotId::new(20))]
    );
}

#[test]
fn plan_tick_manual_preemption_respects_grace_and_slot_end() {
    let grace_period = grace(60);
    let mut run = scheduler::ActiveRun {
        id: scheduler::RunId::new(7),
        origin: scheduler::RunOrigin::Booked {
            slot_id: scheduler::SlotId::new(1),
            kind: scheduler::TestKind::Fuzz,
        },
        capacity_unit_id: unit("unit-a"),
        project_id: scheduler::ProjectId::new(1),
        state: scheduler::ActiveRunState::Running { preemption_requested: true },
        window: window(1000, 5000),
    };

    assert_eq!(
        scheduler::plan_tick(ts(1500), grace_period, &[], std::slice::from_ref(&run)),
        vec![scheduler::ScheduleAction::RequestGracefulStop {
            run_id: run.id,
            reason: scheduler::StopReason::ManualPreemption,
        }]
    );

    run.state = scheduler::ActiveRunState::Stopping {
        started_at: ts(1500),
        reason: scheduler::StopReason::ManualPreemption,
    };

    assert_eq!(
        scheduler::plan_tick(ts(1559), grace_period, &[], std::slice::from_ref(&run)),
        Vec::new()
    );
    assert_eq!(
        scheduler::plan_tick(ts(1560), grace_period, &[], std::slice::from_ref(&run)),
        vec![scheduler::ScheduleAction::ForceKill {
            run_id: run.id,
            reason: scheduler::StopReason::ManualPreemption,
        }]
    );

    run.state = scheduler::ActiveRunState::Stopping {
        started_at: ts(4980),
        reason: scheduler::StopReason::ManualPreemption,
    };
    assert_eq!(
        scheduler::plan_tick(ts(5000), grace_period, &[], &[run]),
        vec![scheduler::ScheduleAction::ForceKill {
            run_id: scheduler::RunId::new(7),
            reason: scheduler::StopReason::SlotEnded,
        }]
    );
}

#[test]
fn plan_tick_with_idle_starts_trims_and_preempts_for_booked_slots() {
    let grace_period = grace(60);
    let booked_later = slot(
        2,
        "unit-a",
        99,
        scheduler::TestKind::Mutation,
        2000,
        3000,
        scheduler::SlotStatus::Scheduled,
    );
    let booked_even_later = slot(
        3,
        "unit-a",
        99,
        scheduler::TestKind::Mutation,
        2500,
        3500,
        scheduler::SlotStatus::Scheduled,
    );
    let cancelled_sooner = slot(
        4,
        "unit-a",
        99,
        scheduler::TestKind::Mutation,
        1500,
        1800,
        scheduler::SlotStatus::Cancelled,
    );
    let expired_scheduled = slot(
        5,
        "unit-a",
        99,
        scheduler::TestKind::Mutation,
        500,
        1000,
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
            grace_period,
            &[
                expired_scheduled.clone(),
                cancelled_sooner.clone(),
                booked_even_later.clone(),
                booked_later.clone(),
            ],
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
            ts(1000),
            grace_period,
            &[booked_later.clone(), booked_even_later],
            &[],
            &[idle_high.clone(), idle_low.clone()],
        ),
        vec![scheduler::ScheduleAction::StartIdle {
            capacity_unit_id: unit("unit-a"),
            project_id: scheduler::ProjectId::new(2),
            window: window(1000, 2000),
        }]
    );

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(1500),
            grace_period,
            std::slice::from_ref(&booked_later),
            &[],
            std::slice::from_ref(&idle_high),
        ),
        vec![scheduler::ScheduleAction::StartIdle {
            capacity_unit_id: unit("unit-a"),
            project_id: scheduler::ProjectId::new(2),
            window: window(1500, 2000),
        }]
    );

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(1940),
            grace_period,
            std::slice::from_ref(&booked_later),
            &[],
            &[idle_low, idle_high.clone()],
        ),
        Vec::new()
    );

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(3940),
            grace_period,
            &[],
            &[],
            std::slice::from_ref(&idle_high),
        ),
        Vec::new()
    );

    let mut idle_run = scheduler::ActiveRun {
        id: scheduler::RunId::new(50),
        origin: scheduler::RunOrigin::Idle,
        capacity_unit_id: unit("unit-a"),
        project_id: scheduler::ProjectId::new(2),
        state: scheduler::ActiveRunState::Running { preemption_requested: false },
        window: window(1000, 4000),
    };

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(1500),
            grace_period,
            &[expired_scheduled, cancelled_sooner],
            std::slice::from_ref(&idle_run),
            &[],
        ),
        Vec::new()
    );

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(1939),
            grace_period,
            std::slice::from_ref(&booked_later),
            std::slice::from_ref(&idle_run),
            &[],
        ),
        Vec::new()
    );

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(1940),
            grace_period,
            std::slice::from_ref(&booked_later),
            std::slice::from_ref(&idle_run),
            &[],
        ),
        vec![scheduler::ScheduleAction::RequestGracefulStop {
            run_id: idle_run.id,
            reason: scheduler::StopReason::BookedSlotPreemption,
        }]
    );

    idle_run.state = scheduler::ActiveRunState::Stopping {
        started_at: ts(1940),
        reason: scheduler::StopReason::BookedSlotPreemption,
    };

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(2000),
            grace_period,
            &[],
            std::slice::from_ref(&idle_run),
            &[],
        ),
        vec![scheduler::ScheduleAction::ForceKill {
            run_id: idle_run.id,
            reason: scheduler::StopReason::BookedSlotPreemption,
        }]
    );

    assert_eq!(
        scheduler::plan_tick_with_idle(
            ts(2000),
            grace_period,
            std::slice::from_ref(&booked_later),
            std::slice::from_ref(&idle_run),
            &[],
        ),
        vec![scheduler::ScheduleAction::ForceKill {
            run_id: idle_run.id,
            reason: scheduler::StopReason::BookedSlotPreemption,
        }]
    );

    assert!(
        idle_run.run_state().transition(scheduler::RunState::Preempted, idle_run.kind()).is_ok()
    );
    assert_eq!(
        scheduler::plan_tick_with_idle(ts(2000), grace_period, &[booked_later], &[], &[]),
        vec![scheduler::ScheduleAction::StartSlot(scheduler::SlotId::new(2))]
    );
}

#[test]
fn plan_tick_zero_grace_force_kills_directly_at_slot_end() {
    let run = scheduler::ActiveRun {
        id: scheduler::RunId::new(11),
        origin: scheduler::RunOrigin::Booked {
            slot_id: scheduler::SlotId::new(1),
            kind: scheduler::TestKind::Mutation,
        },
        capacity_unit_id: unit("unit-a"),
        project_id: scheduler::ProjectId::new(1),
        state: scheduler::ActiveRunState::Running { preemption_requested: false },
        window: window(1000, 2000),
    };

    assert_eq!(
        scheduler::plan_tick(
            ts(1999),
            scheduler::GracePeriod::ZERO,
            &[],
            std::slice::from_ref(&run),
        ),
        Vec::new()
    );
    assert_eq!(
        scheduler::plan_tick(
            ts(2000),
            scheduler::GracePeriod::ZERO,
            &[],
            std::slice::from_ref(&run),
        ),
        vec![scheduler::ScheduleAction::ForceKill {
            run_id: run.id,
            reason: scheduler::StopReason::SlotEnded,
        }]
    );
    assert_eq!(
        run.run_state().transition(scheduler::RunState::Incomplete, run.kind()),
        Ok(scheduler::RunState::Incomplete)
    );
}

#[test]
#[should_panic(expected = "seen_run_ids.insert(run.id)")]
fn plan_tick_rejects_duplicate_run_ids() {
    let run = scheduler::ActiveRun {
        id: scheduler::RunId::new(42),
        origin: scheduler::RunOrigin::Idle,
        capacity_unit_id: unit("unit-a"),
        project_id: scheduler::ProjectId::new(1),
        state: scheduler::ActiveRunState::Running { preemption_requested: false },
        window: window(1000, 2000),
    };
    let _ = scheduler::plan_tick(ts(1100), grace(60), &[], &[run.clone(), run]);
}

#[test]
#[should_panic(expected = "seen.insert(target.target_id)")]
fn redistribute_after_crash_rejects_duplicate_target_progress() {
    let target_id = scheduler::TargetId::new(1);
    let duplicate = [
        scheduler::FuzzTargetProgress {
            target_id,
            state: scheduler::TargetState::Running,
            elapsed_seconds: 10,
        },
        scheduler::FuzzTargetProgress {
            target_id,
            state: scheduler::TargetState::Pending,
            elapsed_seconds: 0,
        },
    ];
    let _ = scheduler::redistribute_after_crash(100, &duplicate, scheduler::TargetId::new(2));
}
