use super::*;

impl World {
    pub(super) fn stage_removed_component_values(
        &self,
        archetype: ArchetypeId,
        row: usize,
        removed_types: &[ComponentTypeId],
    ) -> SmallVec<[BlobVec; 8]> {
        let mut staged = SmallVec::new();
        for &type_id in removed_types {
            let info = self
                .component_registry
                .get(type_id)
                .expect("removed component must be registered");
            let Some(drop_fn) = info.drop_fn else {
                continue;
            };
            let source = self
                .archetypes
                .get(archetype)
                .get_column(type_id)
                .expect("removed component must have a source column")
                .get(row);
            let mut value = BlobVec::new(info.layout, Some(drop_fn), None);
            unsafe { value.push(source) };
            staged.push(value);
        }
        staged
    }

    pub(super) fn component_data_aliases_world(
        &self,
        type_id: ComponentTypeId,
        data: *const u8,
    ) -> bool {
        self.archetypes.tables_iter().any(|table| {
            table
                .get_column(type_id)
                .is_some_and(|column| column.contains_element_ptr(data))
        }) || self.multi_instance_map.contains_element_ptr(type_id, data)
    }

    pub(super) fn finish_component_removals(
        &mut self,
        entity: Entity,
        removed_types: &[ComponentTypeId],
        removed_values: SmallVec<[BlobVec; 8]>,
    ) {
        let base_drop = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(removed_values);
        }));
        if let Err(payload) = base_drop {
            self.cleanup_component_extras(entity, removed_types);
            std::panic::resume_unwind(payload);
        }

        for (index, &type_id) in removed_types.iter().enumerate() {
            if self.multi_instance_map.extra_count(entity, type_id) > 0 {
                let hook_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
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
                let extras_drop = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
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
            let hook_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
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
    ) -> SmallVec<[Option<Box<dyn ComponentColumn>>; 8]> {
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

fn drop_column_without_unwinding(column: Option<Box<dyn ComponentColumn>>) {
    if let Some(column) = column {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(column)));
    }
}
