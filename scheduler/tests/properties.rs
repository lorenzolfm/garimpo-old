fn runner() -> proptest::test_runner::TestRunner {
    proptest::test_runner::TestRunner::new(proptest::test_runner::Config {
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    })
}

fn ts(seconds: i64) -> time::OffsetDateTime {
    match time::OffsetDateTime::from_unix_timestamp(1_700_000_000 + seconds) {
        Ok(instant) => instant,
        Err(error) => unreachable!("valid unix timestamp in test: {error}"),
    }
}

fn unit_strategy() -> impl proptest::strategy::Strategy<Value = scheduler::CapacityUnitId> {
    use proptest::strategy::Strategy as _;
    proptest::sample::select(vec!["unit-a", "unit-b", "unit-c"]).prop_map(|name| {
        match scheduler::CapacityUnitId::new(name) {
            Ok(id) => id,
            Err(error) => unreachable!("valid unit id in test: {error}"),
        }
    })
}

fn status_strategy() -> impl proptest::strategy::Strategy<Value = scheduler::SlotStatus> {
    proptest::sample::select(vec![
        scheduler::SlotStatus::Scheduled,
        scheduler::SlotStatus::Active,
        scheduler::SlotStatus::Completed,
        scheduler::SlotStatus::Cancelled,
    ])
}

fn kind_strategy() -> impl proptest::strategy::Strategy<Value = scheduler::TestKind> {
    proptest::sample::select(vec![scheduler::TestKind::Fuzz, scheduler::TestKind::Mutation])
}

fn window_strategy(
    max_start: i64,
    max_len: i64,
) -> impl proptest::strategy::Strategy<Value = scheduler::TimeWindow> {
    use proptest::strategy::Strategy as _;
    (0_i64..=max_start, 1_i64..=max_len).prop_map(|(start, len)| {
        match scheduler::TimeWindow::new(ts(start), ts(start + len)) {
            Ok(window) => window,
            Err(error) => unreachable!("valid window in test: {error}"),
        }
    })
}

fn booked_slot_strategy() -> impl proptest::strategy::Strategy<Value = scheduler::BookedSlot> {
    use proptest::strategy::Strategy as _;
    (
        1_i64..=500,
        unit_strategy(),
        1_i64..=20,
        kind_strategy(),
        window_strategy(1_000, 300),
        status_strategy(),
    )
        .prop_map(|(id, capacity_unit_id, project_id, kind, window, status)| {
            scheduler::BookedSlot {
                id: scheduler::SlotId::new(id),
                capacity_unit_id,
                project_id: scheduler::ProjectId::new(project_id),
                kind,
                window,
                status,
            }
        })
}

#[test]
fn can_book_rejects_overlaps_admits_adjacent_and_is_order_independent() {
    let strategy = (
        proptest::collection::vec(booked_slot_strategy(), 0..25),
        booked_slot_strategy(),
        proptest::collection::vec(0_usize..100, 0..25),
    );

    runner()
        .run(&strategy, |(existing, candidate_slot, perm_keys)| {
            let candidate = candidate_slot.booking_candidate();
            let result = scheduler::can_book(&existing, &candidate);

            let expected_conflict = existing.iter().any(|slot| {
                !slot.status.is_cancelled()
                    && slot.capacity_unit_id == candidate.capacity_unit_id
                    && slot.window.starts_at() < candidate.window.ends_at()
                    && candidate.window.starts_at() < slot.window.ends_at()
            });
            proptest::prop_assert_eq!(result.is_err(), expected_conflict);

            let mut reversed = existing.clone();
            reversed.reverse();
            proptest::prop_assert_eq!(&result, &scheduler::can_book(&reversed, &candidate));

            let mut indexed: Vec<(usize, scheduler::BookedSlot)> = existing
                .iter()
                .enumerate()
                .map(|(index, slot)| {
                    let key = perm_keys.get(index).copied().unwrap_or(index);
                    (key, slot.clone())
                })
                .collect();
            indexed.sort_by_key(|(key, _)| *key);
            let shuffled: Vec<scheduler::BookedSlot> =
                indexed.into_iter().map(|(_, slot)| slot).collect();
            proptest::prop_assert_eq!(&result, &scheduler::can_book(&shuffled, &candidate));

            let adjacent_window = scheduler::TimeWindow::new(
                candidate.window.ends_at(),
                candidate.window.ends_at() + time::Duration::seconds(60),
            )
            .unwrap();
            let adjacent_slot = scheduler::BookedSlot {
                id: scheduler::SlotId::new(candidate_slot.id.get() + 1_000),
                window: adjacent_window,
                ..candidate_slot.clone()
            };
            proptest::prop_assert_eq!(
                scheduler::can_book(
                    std::slice::from_ref(&candidate_slot),
                    &adjacent_slot.booking_candidate(),
                ),
                Ok(())
            );
            proptest::prop_assert_eq!(
                scheduler::can_book(std::slice::from_ref(&adjacent_slot), &candidate),
                Ok(())
            );

            Ok(())
        })
        .unwrap();
}

#[test]
fn allocate_fuzz_slices_conserves_budget_balances_fairly_and_is_order_independent() {
    use proptest::strategy::Strategy as _;

    let target_ids =
        proptest::collection::vec((1_i64..=40).prop_map(scheduler::TargetId::new), 1..25);
    let strategy = (0_u32..=100_000, target_ids);

    runner()
        .run(&strategy, |(remaining_seconds, targets)| {
            let slices = scheduler::allocate_fuzz_slices(remaining_seconds, &targets);
            let unique: std::collections::BTreeSet<scheduler::TargetId> =
                targets.iter().copied().collect();

            proptest::prop_assert_eq!(slices.len(), unique.len());

            let returned_ids: Vec<scheduler::TargetId> = slices.iter().map(|&(id, _)| id).collect();
            let sorted_unique: Vec<scheduler::TargetId> = unique.iter().copied().collect();
            proptest::prop_assert_eq!(returned_ids, sorted_unique);

            let total: u64 = slices.iter().map(|&(_, secs)| u64::from(secs)).sum();
            proptest::prop_assert_eq!(total, u64::from(remaining_seconds));

            let min_slice = slices.iter().map(|&(_, secs)| secs).min().unwrap();
            let max_slice = slices.iter().map(|&(_, secs)| secs).max().unwrap();
            proptest::prop_assert!(max_slice - min_slice <= 1);

            if u64::from(remaining_seconds) >= u64::try_from(unique.len()).unwrap() {
                proptest::prop_assert!(min_slice >= 1);
            }

            let mut reversed = targets.clone();
            reversed.reverse();
            proptest::prop_assert_eq!(
                &slices,
                &scheduler::allocate_fuzz_slices(remaining_seconds, &reversed)
            );

            let crashed = *unique.iter().next().unwrap();
            let elapsed_on_crashed = min_slice / 2;
            let progress: Vec<scheduler::FuzzTargetProgress> = unique
                .iter()
                .map(|&target_id| scheduler::FuzzTargetProgress {
                    target_id,
                    state: if target_id == crashed {
                        scheduler::TargetState::Running
                    } else {
                        scheduler::TargetState::Pending
                    },
                    elapsed_seconds: if target_id == crashed { elapsed_on_crashed } else { 0 },
                })
                .collect();
            let redistributed =
                scheduler::redistribute_after_crash(remaining_seconds, &progress, crashed);
            proptest::prop_assert!(redistributed.iter().all(|&(id, _)| id != crashed));
            if unique.len() > 1 {
                let redistributed_sum: u64 =
                    redistributed.iter().map(|&(_, secs)| u64::from(secs)).sum();
                proptest::prop_assert_eq!(
                    redistributed_sum,
                    u64::from(remaining_seconds.saturating_sub(elapsed_on_crashed))
                );
            } else {
                proptest::prop_assert!(redistributed.is_empty());
            }

            Ok(())
        })
        .unwrap();
}

#[test]
fn plan_tick_transitions_cleanly_through_lifecycle_without_exceeding_capacity() {
    let slot_specs = proptest::collection::vec(
        (unit_strategy(), kind_strategy(), 0_i64..=600, 10_i64..=200),
        1..16,
    );
    let strategy = (slot_specs, 1_u32..=60);

    runner()
        .run(&strategy, |(specs, grace_secs)| {
            let grace_period = scheduler::GracePeriod::from_seconds(grace_secs).unwrap();
            let mut booked_slots: Vec<scheduler::BookedSlot> = Vec::new();
            for (index, (unit_id, kind, start, len)) in specs.into_iter().enumerate() {
                let id = scheduler::SlotId::new(i64::try_from(index + 1).unwrap());
                let candidate = scheduler::BookedSlot {
                    id,
                    capacity_unit_id: unit_id,
                    project_id: scheduler::ProjectId::new(id.get()),
                    kind,
                    window: scheduler::TimeWindow::new(ts(start), ts(start + len)).unwrap(),
                    status: scheduler::SlotStatus::Scheduled,
                };
                if scheduler::can_book(&booked_slots, &candidate.booking_candidate()).is_ok() {
                    booked_slots.push(candidate);
                }
            }

            let mut ticks: std::collections::BTreeSet<time::OffsetDateTime> =
                std::collections::BTreeSet::new();
            for slot in &booked_slots {
                ticks.insert(slot.window.starts_at());
                let stop_at = slot.window.graceful_stop_at(grace_period);
                ticks.insert(stop_at);
                ticks.insert(slot.window.starts_at() + time::Duration::seconds(1));
                ticks.insert(slot.window.ends_at() - time::Duration::seconds(1));
                ticks.insert(slot.window.ends_at());
                ticks.insert(slot.window.ends_at() + time::Duration::seconds(1));
            }

            let mut active_runs: Vec<scheduler::ActiveRun> = Vec::new();
            let mut next_run_id: i64 = 1;
            let mut lifecycle_stages: std::collections::BTreeMap<
                scheduler::SlotId,
                Vec<&'static str>,
            > = std::collections::BTreeMap::new();

            for now in ticks {
                for run in &mut active_runs {
                    if let scheduler::ActiveRunState::Scheduled { preemption_requested } = run.state
                    {
                        let transitioned = run
                            .run_state()
                            .transition(scheduler::RunState::Running, run.kind())
                            .unwrap();
                        proptest::prop_assert_eq!(transitioned, scheduler::RunState::Running);
                        run.state = scheduler::ActiveRunState::Running { preemption_requested };
                        if let Some(slot_id) = run.slot_id() {
                            lifecycle_stages.entry(slot_id).or_default().push("running");
                        }
                    }
                }

                let actions = scheduler::plan_tick(now, grace_period, &booked_slots, &active_runs);

                let mut rev_slots = booked_slots.clone();
                rev_slots.reverse();
                let mut rev_runs = active_runs.clone();
                rev_runs.reverse();
                let rev_actions = scheduler::plan_tick(now, grace_period, &rev_slots, &rev_runs);
                proptest::prop_assert_eq!(&actions, &rev_actions);

                for action in actions {
                    match action {
                        scheduler::ScheduleAction::StartSlot(slot_id) => {
                            let slot =
                                booked_slots.iter_mut().find(|slot| slot.id == slot_id).unwrap();
                            proptest::prop_assert_eq!(
                                slot.status,
                                scheduler::SlotStatus::Scheduled
                            );
                            proptest::prop_assert!(slot.window.contains(now));
                            let unit_busy = active_runs
                                .iter()
                                .any(|run| run.capacity_unit_id == slot.capacity_unit_id);
                            proptest::prop_assert!(!unit_busy);

                            slot.status =
                                slot.status.transition(scheduler::SlotStatus::Active).unwrap();
                            let run_id = scheduler::RunId::new(next_run_id);
                            next_run_id += 1;
                            active_runs.push(scheduler::ActiveRun {
                                id: run_id,
                                origin: scheduler::RunOrigin::Booked {
                                    slot_id: slot.id,
                                    kind: slot.kind,
                                },
                                capacity_unit_id: slot.capacity_unit_id.clone(),
                                project_id: slot.project_id,
                                state: scheduler::ActiveRunState::Scheduled {
                                    preemption_requested: false,
                                },
                                window: slot.window,
                            });
                            lifecycle_stages.entry(slot.id).or_default().push("scheduled");
                        },
                        scheduler::ScheduleAction::RequestGracefulStop { run_id, reason } => {
                            proptest::prop_assert_eq!(reason, scheduler::StopReason::SlotEnding);
                            let run = active_runs.iter_mut().find(|run| run.id == run_id).unwrap();
                            let transitioned = run
                                .run_state()
                                .transition(scheduler::RunState::Stopping, run.kind())
                                .unwrap();
                            proptest::prop_assert_eq!(transitioned, scheduler::RunState::Stopping);
                            run.state =
                                scheduler::ActiveRunState::Stopping { started_at: now, reason };
                            if let Some(slot_id) = run.slot_id() {
                                lifecycle_stages.entry(slot_id).or_default().push("stopping");
                            }
                        },
                        scheduler::ScheduleAction::ForceKill { run_id, reason } => {
                            proptest::prop_assert_eq!(reason, scheduler::StopReason::SlotEnded);
                            let index =
                                active_runs.iter().position(|run| run.id == run_id).unwrap();
                            let run = active_runs.remove(index);
                            proptest::prop_assert!(now >= run.window.ends_at());
                            let terminal = match run.kind() {
                                scheduler::TestKind::Fuzz => scheduler::RunState::Completed,
                                scheduler::TestKind::Mutation => scheduler::RunState::Incomplete,
                            };
                            let transitioned =
                                run.run_state().transition(terminal, run.kind()).unwrap();
                            proptest::prop_assert_eq!(transitioned, terminal);
                            if let Some(slot_id) = run.slot_id() {
                                lifecycle_stages.entry(slot_id).or_default().push("force_kill");
                                let slot = booked_slots
                                    .iter_mut()
                                    .find(|slot| slot.id == slot_id)
                                    .unwrap();
                                slot.status = slot
                                    .status
                                    .transition(scheduler::SlotStatus::Completed)
                                    .unwrap();
                            }
                        },
                        scheduler::ScheduleAction::StartIdle { .. } => {
                            return Err(proptest::test_runner::TestCaseError::fail(
                                "plan_tick must never emit StartIdle",
                            ));
                        },
                    }
                }

                let mut active_per_unit: std::collections::BTreeMap<
                    scheduler::CapacityUnitId,
                    usize,
                > = std::collections::BTreeMap::new();
                for run in &active_runs {
                    *active_per_unit.entry(run.capacity_unit_id.clone()).or_insert(0) += 1;
                }
                for (_, count) in active_per_unit {
                    proptest::prop_assert!(count <= 1);
                }
            }

            for slot in &booked_slots {
                let stages = lifecycle_stages.get(&slot.id).cloned().unwrap_or_default();
                proptest::prop_assert_eq!(
                    stages,
                    vec!["scheduled", "running", "stopping", "force_kill"]
                );
            }

            Ok(())
        })
        .unwrap();
}

#[test]
fn plan_tick_with_idle_never_exceeds_capacity_and_preempts_for_booked_slots() {
    let strategy = (
        proptest::collection::vec((unit_strategy(), 0_i64..=300, 30_i64..=120), 0..8),
        proptest::collection::vec(
            (unit_strategy(), 1_i64..=10, 0_i64..=300, 60_i64..=200, 0_u32..=20),
            1..8,
        ),
        0_u32..=30,
    );

    runner()
        .run(&strategy, |(booked_specs, idle_specs, grace_secs)| {
            let grace_period = scheduler::GracePeriod::from_seconds(grace_secs).unwrap();
            let mut booked_slots: Vec<scheduler::BookedSlot> = Vec::new();
            for (index, (unit_id, start, len)) in booked_specs.into_iter().enumerate() {
                let candidate = scheduler::BookedSlot {
                    id: scheduler::SlotId::new(i64::try_from(index + 1).unwrap()),
                    capacity_unit_id: unit_id,
                    project_id: scheduler::ProjectId::new(100),
                    kind: scheduler::TestKind::Mutation,
                    window: scheduler::TimeWindow::new(ts(start), ts(start + len)).unwrap(),
                    status: scheduler::SlotStatus::Scheduled,
                };
                if scheduler::can_book(&booked_slots, &candidate.booking_candidate()).is_ok() {
                    booked_slots.push(candidate);
                }
            }

            let idle_candidates: Vec<scheduler::IdleCandidate> = idle_specs
                .into_iter()
                .map(|(unit_id, project_id, start, len, priority)| scheduler::IdleCandidate {
                    capacity_unit_id: unit_id,
                    project_id: scheduler::ProjectId::new(project_id),
                    window: scheduler::TimeWindow::new(ts(start), ts(start + len)).unwrap(),
                    priority,
                })
                .collect();

            let mut active_runs: Vec<scheduler::ActiveRun> = Vec::new();
            let mut next_run_id: i64 = 1;

            for tick in (0_i64..=520).step_by(10) {
                let now = ts(tick);
                let actions = scheduler::plan_tick_with_idle(
                    now,
                    grace_period,
                    &booked_slots,
                    &active_runs,
                    &idle_candidates,
                );

                for action in actions {
                    match action {
                        scheduler::ScheduleAction::StartSlot(slot_id) => {
                            let slot =
                                booked_slots.iter_mut().find(|slot| slot.id == slot_id).unwrap();
                            slot.status =
                                slot.status.transition(scheduler::SlotStatus::Active).unwrap();
                            active_runs.push(scheduler::ActiveRun {
                                id: scheduler::RunId::new(next_run_id),
                                origin: scheduler::RunOrigin::Booked {
                                    slot_id: slot.id,
                                    kind: slot.kind,
                                },
                                capacity_unit_id: slot.capacity_unit_id.clone(),
                                project_id: slot.project_id,
                                state: scheduler::ActiveRunState::Running {
                                    preemption_requested: false,
                                },
                                window: slot.window,
                            });
                            next_run_id += 1;
                        },
                        scheduler::ScheduleAction::StartIdle {
                            capacity_unit_id,
                            project_id,
                            window,
                        } => {
                            proptest::prop_assert!(window.contains(now));
                            proptest::prop_assert_eq!(window.starts_at(), now);
                            proptest::prop_assert!(now < window.graceful_stop_at(grace_period));
                            active_runs.push(scheduler::ActiveRun {
                                id: scheduler::RunId::new(next_run_id),
                                origin: scheduler::RunOrigin::Idle,
                                capacity_unit_id,
                                project_id,
                                state: scheduler::ActiveRunState::Running {
                                    preemption_requested: false,
                                },
                                window,
                            });
                            next_run_id += 1;
                        },
                        scheduler::ScheduleAction::RequestGracefulStop { run_id, reason } => {
                            let run = active_runs.iter_mut().find(|run| run.id == run_id).unwrap();
                            let transitioned = run
                                .run_state()
                                .transition(scheduler::RunState::Stopping, run.kind())
                                .unwrap();
                            proptest::prop_assert_eq!(transitioned, scheduler::RunState::Stopping);
                            run.state =
                                scheduler::ActiveRunState::Stopping { started_at: now, reason };
                        },
                        scheduler::ScheduleAction::ForceKill { run_id, reason } => {
                            let index =
                                active_runs.iter().position(|run| run.id == run_id).unwrap();
                            let run = active_runs.remove(index);
                            let terminal = match reason {
                                scheduler::StopReason::ManualPreemption
                                | scheduler::StopReason::BookedSlotPreemption => {
                                    scheduler::RunState::Preempted
                                },
                                scheduler::StopReason::SlotEnding
                                | scheduler::StopReason::SlotEnded => match run.kind() {
                                    scheduler::TestKind::Fuzz => scheduler::RunState::Completed,
                                    scheduler::TestKind::Mutation => {
                                        scheduler::RunState::Incomplete
                                    },
                                },
                            };
                            let transitioned =
                                run.run_state().transition(terminal, run.kind()).unwrap();
                            proptest::prop_assert_eq!(transitioned, terminal);
                            if let Some(slot_id) = run.slot_id() {
                                let slot = booked_slots
                                    .iter_mut()
                                    .find(|slot| slot.id == slot_id)
                                    .unwrap();
                                slot.status = slot
                                    .status
                                    .transition(scheduler::SlotStatus::Completed)
                                    .unwrap();
                            }
                        },
                    }
                }

                let mut active_per_unit: std::collections::BTreeMap<
                    scheduler::CapacityUnitId,
                    usize,
                > = std::collections::BTreeMap::new();
                for run in &active_runs {
                    *active_per_unit.entry(run.capacity_unit_id.clone()).or_insert(0) += 1;
                }
                for (_, count) in active_per_unit {
                    proptest::prop_assert!(count <= 1);
                }
            }

            Ok(())
        })
        .unwrap();
}
