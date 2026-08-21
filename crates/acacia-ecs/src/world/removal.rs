use super::*;

impl World {
    pub(super) fn finish_component_removals(
        &mut self,
        entity: Entity,
        removed_types: &[ComponentTypeId],
        removed_values: SmallVec<[OwnedValue; 8]>,
    ) {
        let base_drop = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
            drop(removed_values);
        }));
        if let Err(payload) = base_drop {
            self.cleanup_component_extras(entity, removed_types);
            std::panic::resume_unwind(payload);
        }

        for (index, &type_id) in removed_types.iter().enumerate() {
            if self.multi_instance_map.extra_count(entity, type_id) > 0 {
                let hook_result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
                    self.fire_on_remove_hooks(entity, &[type_id]);
                }));
                let extras_after_hook = self.multi_instance_map.take_extras(entity, type_id);
                if let Err(payload) = hook_result {
                    let remaining = &removed_types[index + 1..];
                    let detached_remaining = self.detach_component_extras(entity, remaining);
                    drop_column_without_unwinding(extras_after_hook);
                    for extras in detached_remaining {
                        drop_column_without_unwinding(extras);
                    }
                    std::panic::resume_unwind(payload);
                }
                let extras_drop = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
                    drop(extras_after_hook);
                }));
                if let Err(payload) = extras_drop {
                    let detached_remaining =
                        self.detach_component_extras(entity, &removed_types[index + 1..]);
                    for extras in detached_remaining {
                        drop_column_without_unwinding(extras);
                    }
                    std::panic::resume_unwind(payload);
                }
            }
            let hook_result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
                self.fire_on_remove_hooks(entity, &[type_id]);
            }));
            if let Err(payload) = hook_result {
                let detached_remaining =
                    self.detach_component_extras(entity, &removed_types[index..]);
                for extras in detached_remaining {
                    drop_column_without_unwinding(extras);
                }
                std::panic::resume_unwind(payload);
            }
        }
    }

    fn detach_component_extras(
        &mut self,
        entity: Entity,
        type_ids: &[ComponentTypeId],
    ) -> SmallVec<[Option<OwnedColumn>; 8]> {
        type_ids
            .iter()
            .map(|type_id| self.multi_instance_map.take_extras(entity, *type_id))
            .collect()
    }

    fn cleanup_component_extras(&mut self, entity: Entity, type_ids: &[ComponentTypeId]) {
        let detached = self.detach_component_extras(entity, type_ids);
        for extras in detached {
            drop_column_without_unwinding(extras);
        }
    }
}

fn drop_column_without_unwinding(column: Option<OwnedColumn>) {
    if let Some(column) = column {
        let _ = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| drop(column)));
    }
}
