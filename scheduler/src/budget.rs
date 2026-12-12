#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FuzzTargetProgress {
    pub target_id: crate::types::TargetId,
    pub state: crate::types::TargetState,
    pub elapsed_seconds: u32,
}

#[must_use]
pub fn allocate_fuzz_slices(
    remaining_seconds: u32,
    targets: &[crate::types::TargetId],
) -> Vec<(crate::types::TargetId, u32)> {
    let unique: std::collections::BTreeSet<crate::types::TargetId> =
        targets.iter().copied().collect();
    if unique.is_empty() {
        return Vec::new();
    }

    let (base, mut extra) = match u32::try_from(unique.len()) {
        Ok(count) => (remaining_seconds / count, remaining_seconds % count),
        Err(_) => (0, remaining_seconds),
    };

    let mut slices = Vec::with_capacity(unique.len());
    for target_id in unique {
        let slice = if extra > 0 {
            extra -= 1;
            base + 1
        } else {
            base
        };
        slices.push((target_id, slice));
    }
    slices
}

#[must_use]
pub fn reallocate_remaining_fuzz_slices(
    remaining_slot_seconds: u32,
    targets: &[FuzzTargetProgress],
) -> Vec<(crate::types::TargetId, u32)> {
    let remaining_targets: Vec<crate::types::TargetId> = targets
        .iter()
        .filter(|target| target.state.is_remaining())
        .map(|target| target.target_id)
        .collect();
    allocate_fuzz_slices(remaining_slot_seconds, &remaining_targets)
}

#[must_use]
pub fn redistribute_after_crash(
    slot_budget_seconds: u32,
    targets: &[FuzzTargetProgress],
    crashed_target: crate::types::TargetId,
) -> Vec<(crate::types::TargetId, u32)> {
    let total_elapsed =
        targets.iter().fold(0_u32, |acc, target| acc.saturating_add(target.elapsed_seconds));
    let remaining_seconds = slot_budget_seconds.saturating_sub(total_elapsed);
    let remaining_targets: Vec<crate::types::TargetId> = targets
        .iter()
        .filter(|target| target.target_id != crashed_target && target.state.is_remaining())
        .map(|target| target.target_id)
        .collect();
    allocate_fuzz_slices(remaining_seconds, &remaining_targets)
}

#[must_use]
pub fn finalize_fuzz_targets_on_preemption(
    targets: &[FuzzTargetProgress],
) -> Vec<FuzzTargetProgress> {
    targets
        .iter()
        .map(|target| {
            let state = match target.state {
                crate::types::TargetState::Running => crate::types::TargetState::Preempted,
                crate::types::TargetState::Pending => crate::types::TargetState::Skipped,
                terminal => terminal,
            };
            FuzzTargetProgress {
                target_id: target.target_id,
                state,
                elapsed_seconds: target.elapsed_seconds,
            }
        })
        .collect()
}

#[must_use]
pub fn resolve_fuzz_run_state(
    targets: &[crate::types::TargetState],
    was_preempted: bool,
) -> crate::types::RunState {
    if was_preempted {
        return crate::types::RunState::Preempted;
    }
    if targets.iter().any(|state| matches!(state, crate::types::TargetState::Failed)) {
        return crate::types::RunState::Failed;
    }
    if targets.iter().any(|state| matches!(state, crate::types::TargetState::Crashed)) {
        return crate::types::RunState::Crashed;
    }
    crate::types::RunState::Completed
}
