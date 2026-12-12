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
    assert!(targets.len() <= crate::types::TARGETS_MAX);

    let unique: std::collections::BTreeSet<crate::types::TargetId> =
        targets.iter().copied().collect();
    if unique.is_empty() {
        return Vec::new();
    }

    let unique_len = unique.len();
    let Ok(count) = u32::try_from(unique_len) else {
        unreachable!("bounded TARGETS_MAX always fits in u32");
    };
    assert!(count > 0);

    let base = remaining_seconds / count;
    let mut extra = remaining_seconds % count;
    assert_eq!(base.checked_mul(count).and_then(|v| v.checked_add(extra)), Some(remaining_seconds));

    let mut slices = Vec::with_capacity(unique_len);
    let mut allocated_total: u64 = 0;
    for target_id in unique {
        let slice = if extra > 0 {
            extra -= 1;
            base + 1
        } else {
            base
        };
        allocated_total += u64::from(slice);
        slices.push((target_id, slice));
    }

    assert_eq!(extra, 0);
    assert_eq!(slices.len(), unique_len);
    assert_eq!(allocated_total, u64::from(remaining_seconds));
    slices
}

#[must_use]
pub fn reallocate_remaining_fuzz_slices(
    remaining_slot_seconds: u32,
    targets: &[FuzzTargetProgress],
) -> Vec<(crate::types::TargetId, u32)> {
    assert!(targets.len() <= crate::types::TARGETS_MAX);
    assert_unique_target_progress(targets);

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
    assert!(targets.len() <= crate::types::TARGETS_MAX);
    assert_unique_target_progress(targets);

    let total_elapsed =
        targets.iter().fold(0_u32, |acc, target| acc.saturating_add(target.elapsed_seconds));
    let remaining_seconds = slot_budget_seconds.saturating_sub(total_elapsed);
    let remaining_targets: Vec<crate::types::TargetId> = targets
        .iter()
        .filter(|target| target.target_id != crashed_target && target.state.is_remaining())
        .map(|target| target.target_id)
        .collect();
    let slices = allocate_fuzz_slices(remaining_seconds, &remaining_targets);
    assert!(slices.iter().all(|&(target_id, _)| target_id != crashed_target));
    slices
}

#[must_use]
pub fn finalize_fuzz_targets_on_preemption(
    targets: &[FuzzTargetProgress],
) -> Vec<FuzzTargetProgress> {
    assert!(targets.len() <= crate::types::TARGETS_MAX);
    assert_unique_target_progress(targets);

    let finalized: Vec<FuzzTargetProgress> = targets
        .iter()
        .map(|target| {
            let state = match target.state {
                crate::types::TargetState::Running => crate::types::TargetState::Preempted,
                crate::types::TargetState::Pending => crate::types::TargetState::Skipped,
                terminal => terminal,
            };
            assert!(state.is_terminal());
            FuzzTargetProgress {
                target_id: target.target_id,
                state,
                elapsed_seconds: target.elapsed_seconds,
            }
        })
        .collect();
    assert_eq!(finalized.len(), targets.len());
    finalized
}

#[must_use]
pub fn resolve_fuzz_run_state(
    targets: &[crate::types::TargetState],
    was_preempted: bool,
) -> crate::types::RunState {
    assert!(targets.len() <= crate::types::TARGETS_MAX);

    let resolved = if was_preempted {
        crate::types::RunState::Preempted
    } else {
        for &state in targets {
            assert!(state.is_terminal());
        }
        if targets.iter().any(|state| matches!(state, crate::types::TargetState::Preempted)) {
            crate::types::RunState::Preempted
        } else if targets.iter().any(|state| matches!(state, crate::types::TargetState::Failed)) {
            crate::types::RunState::Failed
        } else if targets.iter().any(|state| matches!(state, crate::types::TargetState::Crashed)) {
            crate::types::RunState::Crashed
        } else {
            crate::types::RunState::Completed
        }
    };

    assert!(resolved.is_terminal());
    assert_ne!(resolved, crate::types::RunState::Incomplete);
    resolved
}

fn assert_unique_target_progress(targets: &[FuzzTargetProgress]) {
    let mut seen: std::collections::BTreeSet<crate::types::TargetId> =
        std::collections::BTreeSet::new();
    for target in targets {
        assert!(seen.insert(target.target_id));
    }
    assert_eq!(seen.len(), targets.len());
}
