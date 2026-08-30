use super::*;

impl ScriptDispatchIndex {
    #[cfg(test)]
    pub(crate) fn ordered(&self) -> impl Iterator<Item = &IndexedScript> {
        debug_assert!(!self.order_dirty);
        self.entries.iter().map(|entry| &entry.script)
    }

    pub(crate) fn update_phase(&self) -> impl Iterator<Item = &IndexedScript> {
        debug_assert!(!self.order_dirty && !self.phase_indexes_dirty);
        self.update_entries
            .iter()
            .map(|&position| &self.entries[position].script)
    }

    pub(crate) fn tick_phase(&self, mask_bit: u16) -> impl Iterator<Item = &IndexedScript> {
        debug_assert!(!self.order_dirty && !self.phase_indexes_dirty);
        let positions = match mask_bit {
            CallbackMask::CB_FIXED => &self.fixed_entries,
            CallbackMask::CB_LATE => &self.late_entries,
            _ => panic!("unsupported indexed script tick phase mask {mask_bit}"),
        };
        positions
            .iter()
            .map(|&position| &self.entries[position].script)
    }

    /// Every indexed script implementing `mask_bit`, in dispatch order.
    ///
    /// Application signals arrive at most once per frame, so they walk the whole
    /// ordered list instead of paying for a standing position list per bit the
    /// way the per-frame tick phases do. Reads no phase index, so it needs only
    /// the ordering to be settled.
    pub(crate) fn signal_phase(&self, mask_bit: u16) -> impl Iterator<Item = &IndexedScript> {
        debug_assert!(!self.order_dirty);
        self.entries
            .iter()
            .map(|entry| &entry.script)
            .filter(move |script| CallbackMask(script.callback_mask).has(mask_bit))
    }

    pub(super) fn rebuild_derived_indexes(&mut self) {
        self.positions.clear();
        self.by_entity.clear();
        for (position, entry) in self.entries.iter().enumerate() {
            self.positions.insert(entry.script.key, position);
            self.by_entity
                .entry(entry.script.key.entity)
                .or_default()
                .push(entry.script.key);
        }
        self.phase_activity_dirty
            .retain(|entity| self.by_entity.contains_key(entity));
        self.transition_activity_dirty
            .retain(|entity| self.by_entity.contains_key(entity));
        self.rebuild_phase_indexes();
        self.order_dirty = false;
        #[cfg(test)]
        {
            self.derived_rebuild_count = self.derived_rebuild_count.wrapping_add(1);
        }
    }

    pub(super) fn prepare_dispatch(&mut self) {
        if self.order_dirty {
            self.entries.sort_by_key(|entry| entry.sort_key);
            self.rebuild_derived_indexes();
        } else if self.phase_indexes_dirty {
            self.rebuild_phase_indexes();
        }
    }

    fn rebuild_phase_indexes(&mut self) {
        self.update_entries.clear();
        self.fixed_entries.clear();
        self.late_entries.clear();
        for (position, entry) in self.entries.iter().enumerate() {
            let script = &entry.script;
            let mask = CallbackMask(script.callback_mask);
            if script.started == 0 || mask.has(CallbackMask::CB_UPDATE) {
                self.update_entries.push(position);
            }
            if mask.has(CallbackMask::CB_FIXED) {
                self.fixed_entries.push(position);
            }
            if mask.has(CallbackMask::CB_LATE) {
                self.late_entries.push(position);
            }
        }
        self.phase_indexes_dirty = false;
    }
}
