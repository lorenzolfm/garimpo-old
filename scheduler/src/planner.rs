#[must_use]
pub fn plan_tick(
    now: time::OffsetDateTime,
    grace_period: time::Duration,
    booked_slots: &[crate::types::BookedSlot],
    active_runs: &[crate::types::ActiveRun],
) -> Vec<crate::types::ScheduleAction> {
    plan_tick_with_idle(now, grace_period, booked_slots, active_runs, &[])
}

#[must_use]
pub fn plan_tick_with_idle(
    now: time::OffsetDateTime,
    grace_period: time::Duration,
    booked_slots: &[crate::types::BookedSlot],
    active_runs: &[crate::types::ActiveRun],
    idle_candidates: &[crate::types::IdleCandidate],
) -> Vec<crate::types::ScheduleAction> {
    let effective_grace =
        if grace_period.is_negative() { time::Duration::ZERO } else { grace_period };

    let mut actions = Vec::new();
    let mut occupied_units: std::collections::BTreeSet<&crate::types::CapacityUnitId> =
        std::collections::BTreeSet::new();
    let mut seen_run_ids: std::collections::BTreeSet<crate::types::RunId> =
        std::collections::BTreeSet::new();

    let mut sorted_runs: Vec<&crate::types::ActiveRun> =
        active_runs.iter().filter(|run| run.state.is_active()).collect();
    sorted_runs.sort_by_key(|run| run.id);

    for run in sorted_runs {
        if !seen_run_ids.insert(run.id) {
            continue;
        }
        occupied_units.insert(&run.capacity_unit_id);
        if let Some(action) = evaluate_active_run(now, effective_grace, booked_slots, run) {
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
                if candidate_key < existing_key {
                    *existing = slot;
                }
            })
            .or_insert(slot);
    }

    for (unit_id, slot) in due_slots_by_unit {
        occupied_units.insert(unit_id);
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
        if has_booked_slot_within_grace(
            now,
            effective_grace,
            booked_slots,
            &candidate.capacity_unit_id,
        ) {
            continue;
        }
        let Some(trimmed_window) = trim_idle_window(now, booked_slots, candidate) else {
            continue;
        };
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
                if candidate_key < existing_key {
                    *existing = (candidate, trimmed_window);
                }
            })
            .or_insert((candidate, trimmed_window));
    }

    for (_, (candidate, window)) in idle_by_unit {
        actions.push(crate::types::ScheduleAction::StartIdle {
            capacity_unit_id: candidate.capacity_unit_id.clone(),
            project_id: candidate.project_id,
            window,
        });
    }

    actions.sort();
    actions
}

fn evaluate_active_run(
    now: time::OffsetDateTime,
    effective_grace: time::Duration,
    booked_slots: &[crate::types::BookedSlot],
    run: &crate::types::ActiveRun,
) -> Option<crate::types::ScheduleAction> {
    let next_booked = if run.is_idle() {
        next_scheduled_booked_slot(now, booked_slots, &run.capacity_unit_id)
    } else {
        None
    };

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

    let booked_within_grace = next_booked.is_some_and(|slot| {
        slot.window.starts_at().checked_sub(effective_grace).is_none_or(|stop_at| now >= stop_at)
    });

    if run.state == crate::types::RunState::Stopping {
        let grace_expired = run.stopping_at.is_some_and(|started_stopping| {
            started_stopping.checked_add(effective_grace).is_some_and(|deadline| now >= deadline)
        });
        if grace_expired {
            let reason = if run.preemption_requested {
                crate::types::StopReason::ManualPreemption
            } else if booked_within_grace {
                crate::types::StopReason::BookedSlotPreemption
            } else {
                crate::types::StopReason::SlotEnded
            };
            return Some(crate::types::ScheduleAction::ForceKill { run_id: run.id, reason });
        }
        return None;
    }

    if run.preemption_requested {
        return Some(crate::types::ScheduleAction::RequestGracefulStop {
            run_id: run.id,
            reason: crate::types::StopReason::ManualPreemption,
        });
    }

    if booked_within_grace {
        return Some(crate::types::ScheduleAction::RequestGracefulStop {
            run_id: run.id,
            reason: crate::types::StopReason::BookedSlotPreemption,
        });
    }

    if now >= run.window.graceful_stop_at(effective_grace) {
        return Some(crate::types::ScheduleAction::RequestGracefulStop {
            run_id: run.id,
            reason: crate::types::StopReason::SlotEnding,
        });
    }

    None
}

fn next_scheduled_booked_slot<'a>(
    now: time::OffsetDateTime,
    booked_slots: &'a [crate::types::BookedSlot],
    unit_id: &crate::types::CapacityUnitId,
) -> Option<&'a crate::types::BookedSlot> {
    booked_slots
        .iter()
        .filter(|slot| {
            slot.status == crate::types::SlotStatus::Scheduled
                && &slot.capacity_unit_id == unit_id
                && slot.window.ends_at() > now
        })
        .min_by_key(|slot| (slot.window.starts_at(), slot.window.ends_at(), slot.id))
}

fn has_booked_slot_within_grace(
    now: time::OffsetDateTime,
    effective_grace: time::Duration,
    booked_slots: &[crate::types::BookedSlot],
    unit_id: &crate::types::CapacityUnitId,
) -> bool {
    let Some(next) = next_scheduled_booked_slot(now, booked_slots, unit_id) else {
        return false;
    };
    match now.checked_add(effective_grace) {
        Some(limit) => next.window.starts_at() <= limit,
        None => true,
    }
}

fn trim_idle_window(
    now: time::OffsetDateTime,
    booked_slots: &[crate::types::BookedSlot],
    candidate: &crate::types::IdleCandidate,
) -> Option<crate::types::TimeWindow> {
    let end = match next_scheduled_booked_slot(now, booked_slots, &candidate.capacity_unit_id) {
        Some(next) if next.window.starts_at() < candidate.window.ends_at() => {
            next.window.starts_at()
        },
        _ => candidate.window.ends_at(),
    };
    crate::types::TimeWindow::new(candidate.window.starts_at(), end).ok()
}
