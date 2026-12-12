#[must_use]
pub fn plan_tick(
    now: time::OffsetDateTime,
    grace_period: crate::types::GracePeriod,
    booked_slots: &[crate::types::BookedSlot],
    active_runs: &[crate::types::ActiveRun],
) -> Vec<crate::types::ScheduleAction> {
    plan_tick_with_idle(now, grace_period, booked_slots, active_runs, &[])
}

#[must_use]
pub fn plan_tick_with_idle(
    now: time::OffsetDateTime,
    grace_period: crate::types::GracePeriod,
    booked_slots: &[crate::types::BookedSlot],
    active_runs: &[crate::types::ActiveRun],
    idle_candidates: &[crate::types::IdleCandidate],
) -> Vec<crate::types::ScheduleAction> {
    assert!(booked_slots.len() <= crate::types::SLOTS_MAX);
    assert!(active_runs.len() <= crate::types::ACTIVE_RUNS_MAX);
    assert!(idle_candidates.len() <= crate::types::IDLE_CANDIDATES_MAX);

    let next_scheduled_by_unit = index_next_scheduled_slots(now, booked_slots);

    let mut actions = Vec::new();
    let mut occupied_units: std::collections::BTreeSet<&crate::types::CapacityUnitId> =
        std::collections::BTreeSet::new();
    let mut seen_run_ids: std::collections::BTreeSet<crate::types::RunId> =
        std::collections::BTreeSet::new();

    let mut sorted_runs: Vec<&crate::types::ActiveRun> = active_runs.iter().collect();
    sorted_runs.sort_by_key(|run| run.id);

    for run in sorted_runs {
        assert!(seen_run_ids.insert(run.id));
        occupied_units.insert(&run.capacity_unit_id);
        let next_booked = if run.is_idle() {
            next_scheduled_by_unit.get(&run.capacity_unit_id).copied()
        } else {
            None
        };
        if let Some(action) = evaluate_active_run(now, grace_period, next_booked, run) {
            actions.push(action);
        }
    }

    let mut due_slots_by_unit: std::collections::BTreeMap<
        &crate::types::CapacityUnitId,
        &crate::types::BookedSlot,
    > = std::collections::BTreeMap::new();

    for slot in booked_slots {
        if slot.status != crate::types::SlotStatus::Scheduled
            || !slot.window.contains(now)
            || occupied_units.contains(&slot.capacity_unit_id)
        {
            continue;
        }
        due_slots_by_unit
            .entry(&slot.capacity_unit_id)
            .and_modify(|existing| {
                let candidate_key = (slot.window.starts_at(), slot.window.ends_at(), slot.id);
                let existing_key =
                    (existing.window.starts_at(), existing.window.ends_at(), existing.id);
                if candidate_key.cmp(&existing_key) == std::cmp::Ordering::Less {
                    *existing = slot;
                }
            })
            .or_insert(slot);
    }

    for (unit_id, slot) in due_slots_by_unit {
        assert!(occupied_units.insert(unit_id));
        actions.push(crate::types::ScheduleAction::StartSlot(slot.id));
    }

    let mut idle_by_unit: std::collections::BTreeMap<
        &crate::types::CapacityUnitId,
        (&crate::types::IdleCandidate, crate::types::TimeWindow),
    > = std::collections::BTreeMap::new();

    for candidate in idle_candidates {
        if occupied_units.contains(&candidate.capacity_unit_id) || !candidate.window.contains(now) {
            continue;
        }
        let next_booked = next_scheduled_by_unit.get(&candidate.capacity_unit_id).copied();
        let Some(trimmed_window) = trim_idle_window(now, next_booked, candidate) else {
            continue;
        };
        if now >= trimmed_window.graceful_stop_at(grace_period) {
            continue;
        }
        idle_by_unit
            .entry(&candidate.capacity_unit_id)
            .and_modify(|existing| {
                let candidate_key = (
                    std::cmp::Reverse(candidate.priority),
                    candidate.project_id,
                    trimmed_window.starts_at(),
                    trimmed_window.ends_at(),
                );
                let existing_key = (
                    std::cmp::Reverse(existing.0.priority),
                    existing.0.project_id,
                    existing.1.starts_at(),
                    existing.1.ends_at(),
                );
                if candidate_key.cmp(&existing_key) == std::cmp::Ordering::Less {
                    *existing = (candidate, trimmed_window);
                }
            })
            .or_insert((candidate, trimmed_window));
    }

    for (unit_id, (candidate, window)) in idle_by_unit {
        assert!(occupied_units.insert(unit_id));
        assert!(window.contains(now));
        actions.push(crate::types::ScheduleAction::StartIdle {
            capacity_unit_id: candidate.capacity_unit_id.clone(),
            project_id: candidate.project_id,
            window,
        });
    }

    actions.sort();
    actions
}

fn index_next_scheduled_slots<'a>(
    now: time::OffsetDateTime,
    booked_slots: &'a [crate::types::BookedSlot],
) -> std::collections::BTreeMap<&'a crate::types::CapacityUnitId, &'a crate::types::BookedSlot> {
    assert!(booked_slots.len() <= crate::types::SLOTS_MAX);

    let mut by_unit: std::collections::BTreeMap<
        &'a crate::types::CapacityUnitId,
        &'a crate::types::BookedSlot,
    > = std::collections::BTreeMap::new();

    for slot in booked_slots {
        if slot.status != crate::types::SlotStatus::Scheduled || slot.window.ends_at() <= now {
            continue;
        }
        by_unit
            .entry(&slot.capacity_unit_id)
            .and_modify(|existing| {
                let candidate_key = (slot.window.starts_at(), slot.window.ends_at(), slot.id);
                let existing_key =
                    (existing.window.starts_at(), existing.window.ends_at(), existing.id);
                if candidate_key.cmp(&existing_key) == std::cmp::Ordering::Less {
                    *existing = slot;
                }
            })
            .or_insert(slot);
    }

    assert!(by_unit.len() <= booked_slots.len());
    by_unit
}

fn evaluate_active_run(
    now: time::OffsetDateTime,
    grace_period: crate::types::GracePeriod,
    next_booked: Option<&crate::types::BookedSlot>,
    run: &crate::types::ActiveRun,
) -> Option<crate::types::ScheduleAction> {
    if next_booked.is_some() {
        assert!(run.is_idle());
    }

    let booked_started = next_booked.is_some_and(|slot| now >= slot.window.starts_at());
    if booked_started {
        return Some(crate::types::ScheduleAction::ForceKill {
            run_id: run.id,
            reason: crate::types::StopReason::BookedSlotPreemption,
        });
    }

    if now >= run.window.ends_at() {
        return Some(crate::types::ScheduleAction::ForceKill {
            run_id: run.id,
            reason: crate::types::StopReason::SlotEnded,
        });
    }

    let grace_duration = grace_period.as_duration();

    match run.state {
        crate::types::ActiveRunState::Stopping { started_at, reason } => {
            let grace_expired =
                started_at.checked_add(grace_duration).is_some_and(|deadline| now >= deadline);
            if grace_expired {
                let force_reason = reason.escalate_to_force_kill();
                assert_ne!(force_reason, crate::types::StopReason::SlotEnding);
                return Some(crate::types::ScheduleAction::ForceKill {
                    run_id: run.id,
                    reason: force_reason,
                });
            }
            None
        },
        crate::types::ActiveRunState::Scheduled { preemption_requested }
        | crate::types::ActiveRunState::Running { preemption_requested } => {
            if preemption_requested {
                return Some(crate::types::ScheduleAction::RequestGracefulStop {
                    run_id: run.id,
                    reason: crate::types::StopReason::ManualPreemption,
                });
            }
            let booked_within_grace = next_booked.is_some_and(|slot| {
                slot.window
                    .starts_at()
                    .checked_sub(grace_duration)
                    .is_none_or(|stop_at| now >= stop_at)
            });
            if booked_within_grace {
                return Some(crate::types::ScheduleAction::RequestGracefulStop {
                    run_id: run.id,
                    reason: crate::types::StopReason::BookedSlotPreemption,
                });
            }
            if now >= run.window.graceful_stop_at(grace_period) {
                return Some(crate::types::ScheduleAction::RequestGracefulStop {
                    run_id: run.id,
                    reason: crate::types::StopReason::SlotEnding,
                });
            }
            None
        },
    }
}

fn trim_idle_window(
    now: time::OffsetDateTime,
    next_booked: Option<&crate::types::BookedSlot>,
    candidate: &crate::types::IdleCandidate,
) -> Option<crate::types::TimeWindow> {
    assert!(candidate.window.contains(now));

    let end = next_booked.map_or(candidate.window.ends_at(), |next| {
        std::cmp::min(next.window.starts_at(), candidate.window.ends_at())
    });
    if end <= now {
        return None;
    }

    match crate::types::TimeWindow::new(now, end) {
        Ok(window) => {
            assert_eq!(window.starts_at(), now);
            assert!(window.ends_at() <= candidate.window.ends_at());
            Some(window)
        },
        Err(
            crate::types::TimeWindowError::NonPositiveDuration
            | crate::types::TimeWindowError::ExceedsMaxDuration,
        ) => unreachable!("sub-window of validated TimeWindow with now < end is always valid"),
    }
}
