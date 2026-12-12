#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BookingConflict {
    pub capacity_unit_id: crate::types::CapacityUnitId,
    pub conflicting_slot_id: crate::types::SlotId,
    pub conflicting_window: crate::types::TimeWindow,
    pub candidate_window: crate::types::TimeWindow,
}

impl std::fmt::Display for BookingConflict {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "capacity unit {} is already booked by slot {}",
            self.capacity_unit_id, self.conflicting_slot_id,
        )
    }
}

impl std::error::Error for BookingConflict {}

pub fn can_book(
    existing_slots: &[crate::types::BookedSlot],
    candidate: &crate::types::BookingCandidate,
) -> Result<(), BookingConflict> {
    assert!(existing_slots.len() <= crate::types::SLOTS_MAX);

    let conflict = existing_slots
        .iter()
        .filter(|slot| {
            slot.status.holds_reservation()
                && slot.capacity_unit_id == candidate.capacity_unit_id
                && slot.window.overlaps(candidate.window)
        })
        .min_by_key(|slot| (slot.window.starts_at(), slot.window.ends_at(), slot.id));

    match conflict {
        Some(slot) => {
            assert!(slot.status.holds_reservation());
            assert_eq!(slot.capacity_unit_id, candidate.capacity_unit_id);
            assert!(slot.window.overlaps(candidate.window));
            Err(BookingConflict {
                capacity_unit_id: candidate.capacity_unit_id.clone(),
                conflicting_slot_id: slot.id,
                conflicting_window: slot.window,
                candidate_window: candidate.window,
            })
        },
        None => Ok(()),
    }
}

#[must_use]
pub fn slots_in_window(
    slots: &[crate::types::BookedSlot],
    window: crate::types::TimeWindow,
) -> Vec<&crate::types::BookedSlot> {
    assert!(slots.len() <= crate::types::SLOTS_MAX);

    let mut matching: Vec<&crate::types::BookedSlot> = slots
        .iter()
        .filter(|slot| slot.status.holds_reservation() && slot.window.overlaps(window))
        .collect();
    matching.sort_by_key(|slot| {
        (slot.window.starts_at(), slot.window.ends_at(), &slot.capacity_unit_id, slot.id)
    });
    assert!(matching.len() <= slots.len());
    matching
}

#[must_use]
pub fn peak_occupied_units(
    slots: &[crate::types::BookedSlot],
    window: crate::types::TimeWindow,
) -> usize {
    assert!(slots.len() <= crate::types::SLOTS_MAX);

    let mut events: Vec<(time::OffsetDateTime, bool, &crate::types::CapacityUnitId)> = Vec::new();
    for slot in slots {
        if !slot.status.holds_reservation() || !slot.window.overlaps(window) {
            continue;
        }
        let clamped_start = std::cmp::max(slot.window.starts_at(), window.starts_at());
        let clamped_end = std::cmp::min(slot.window.ends_at(), window.ends_at());
        assert!(clamped_start < clamped_end);
        events.push((clamped_start, true, &slot.capacity_unit_id));
        events.push((clamped_end, false, &slot.capacity_unit_id));
    }

    events.sort_by_key(|&(instant, is_start, _)| (instant, is_start));

    let mut active_counts: std::collections::BTreeMap<&crate::types::CapacityUnitId, usize> =
        std::collections::BTreeMap::new();
    let mut peak: usize = 0;

    for (_, is_start, unit_id) in events {
        if is_start {
            let count = active_counts.entry(unit_id).or_insert(0);
            *count += 1;
            if active_counts.len() > peak {
                peak = active_counts.len();
            }
        } else {
            let Some(count) = active_counts.get_mut(unit_id) else {
                unreachable!("sweep-line end event always follows a matching start event");
            };
            assert!(*count > 0);
            *count -= 1;
            if *count == 0 {
                let removed = active_counts.remove(unit_id);
                assert!(removed.is_some());
            }
        }
    }

    assert!(active_counts.is_empty());
    assert!(peak <= slots.len());
    peak
}
