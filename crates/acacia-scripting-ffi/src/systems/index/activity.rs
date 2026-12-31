use super::*;

impl ScriptDispatchIndex {
    fn mark_activity_dirty(&mut self, entity: Entity) {
        if self.by_entity.contains_key(&entity) {
            self.phase_activity_dirty.insert(entity);
            self.transition_activity_dirty.insert(entity);
        }
    }

    /// Queue a script just indexed whose stored lifecycle state is not the
    /// one the world gives it, so the enable or disable it is owed is sent.
    /// A script indexed in step with its store entry is never queued, and the
    /// world's change logs report every later change.
    pub(super) fn queue_owed_transition(&mut self, entity: Entity, active: bool, lifecycle_active: bool) {
        if active != lifecycle_active {
            self.transition_activity_dirty.insert(entity);
        }
    }

    /// Mark every indexed entity whose activity in the hierarchy changed, or
    /// on which a component started or stopped being active, since the last
    /// capture. The script attachment is such a component, so this reaches
    /// every enable bit written in the world without visiting the scripts
    /// that did not change.
    pub(crate) fn capture_activity_changes(&mut self, world: &World) {
        let read = world.change_read(&self.activity_changes);
        let changed = world
            .iter_activity_changes(read)
            .map(|change| change.entity)
            .chain(world.iter_component_activity_changes(read).map(|change| change.entity))
            .filter(|entity| self.by_entity.contains_key(entity))
            .collect::<Vec<_>>();
        for entity in changed {
            self.mark_activity_dirty(entity);
        }
        self.activity_changes.commit(read);
    }

    pub(super) fn refresh_phase_activity(&mut self, world: &World) {
        let dirty = std::mem::take(&mut self.phase_activity_dirty);
        for entity in dirty {
            if !world.is_alive(entity) {
                self.remove_entity(entity);
                continue;
            }
            let active = world.is_active_in_hierarchy(entity);
            let Some(keys) = self.by_entity.get(&entity) else {
                continue;
            };
            for key in keys {
                if let Some(position) = self.positions.get(key).copied() {
                    let entry = &mut self.entries[position].script;
                    entry.phase_active_in_hierarchy = active;
                    entry.enabled = u8::from(acacia_scripting_core::managed_component::is_enabled(
                        world,
                        entity,
                        key.script_type_id,
                    ));
                }
            }
        }
    }

    pub(crate) fn collect_active_transitions(
        &mut self,
        world: &World,
        transitions: &mut Vec<(DispatchAttachmentKey, u64, u64, u64, u16, bool)>,
    ) {
        let dirty = std::mem::take(&mut self.transition_activity_dirty);
        let mut live = Vec::with_capacity(dirty.len());
        let mut dead = Vec::new();
        for entity in dirty {
            self.phase_activity_dirty.remove(&entity);
            if !world.is_alive(entity) {
                dead.push(entity);
                continue;
            }
            live.push((entity, world.is_active_in_hierarchy(entity)));
        }
        for entity in dead {
            self.remove_entity(entity);
        }
        self.prepare_dispatch();

        let mut changed = Vec::new();
        for (entity, active) in live {
            let Some(keys) = self.by_entity.get(&entity) else {
                continue;
            };
            for key in keys {
                let Some(position) = self.positions.get(key).copied() else {
                    continue;
                };
                changed.push((position, active));
            }
        }
        changed.sort_unstable_by_key(|&(position, _)| position);
        for (position, active) in changed {
            let entry = &mut self.entries[position].script;
            let enabled =
                acacia_scripting_core::managed_component::is_enabled(world, entry.key.entity, entry.key.script_type_id);
            let effective_active = active && enabled;
            let lifecycle_active = world
                .get_resource::<ManagedScriptStore>()
                .and_then(|store| {
                    store
                        .get(entry.key.entity, entry.key.script_type_id)
                        .map(|stored| stored.is_lifecycle_active())
                })
                .unwrap_or(false);
            if effective_active != lifecycle_active {
                transitions.push((
                    DispatchAttachmentKey {
                        key: entry.key,
                        attachment_identity: entry.attachment_identity,
                    },
                    entry.gc_handle,
                    entry.entity_bits,
                    entry.script_type_id,
                    entry.callback_mask,
                    effective_active,
                ));
            }
            entry.enabled = u8::from(enabled);
            entry.active_in_hierarchy = active;
            entry.phase_active_in_hierarchy = active;
        }
    }

    pub(crate) fn handles_for_entity(
        &self,
        world: &World,
        store: &ManagedScriptStore,
        entity: Entity,
        enabled_only: bool,
    ) -> Option<Vec<u64>> {
        let keys = self.by_entity.get(&entity)?;
        let mut handles = keys
            .iter()
            .filter_map(|key| self.positions.get(key).copied())
            .filter_map(|position| {
                let dispatch = &self.entries[position];
                let entry = &dispatch.script;
                let stored = store.get(entry.key.entity, entry.key.script_type_id)?;
                let slot = stored.slot();
                if slot.gc_handle == 0
                    || slot.entity_bits != entry.entity_bits
                    || super::super::teardown::is_script_retiring(world, entry.key.entity, entry.key.script_type_id)
                    || acacia_scripting_core::script_teardown::is_script_attachment_retiring(
                        world,
                        entry.key.entity,
                        entry.key.script_type_id,
                        stored.attachment_identity(),
                    )
                    || (enabled_only
                        && !acacia_scripting_core::managed_component::is_enabled(
                            world,
                            entry.key.entity,
                            entry.key.script_type_id,
                        ))
                {
                    return None;
                }
                Some((dispatch.sort_key, slot.gc_handle))
            })
            .collect::<Vec<_>>();
        handles.sort_unstable_by_key(|(sort_key, _)| *sort_key);
        Some(handles.into_iter().map(|(_, handle)| handle).collect())
    }
}
