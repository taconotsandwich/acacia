use acacia_core::Entity;
use acacia_scripting_core::{ManagedScriptStore, PendingScriptFieldOrigin, PendingScriptFields};

#[derive(Clone)]
pub(super) struct ManagedScriptRetrySnapshot {
    store: Option<ManagedScriptStore>,
    pending: Vec<(Entity, PendingScriptFields)>,
}

impl ManagedScriptRetrySnapshot {
    pub(super) fn capture(world: &acacia_ecs::World) -> Self {
        let component_id = acacia_core::ComponentTypeId::of::<PendingScriptFields>();
        let pending = world
            .iter_component_by_id(component_id)
            .map(|(entity, ptr)| {
                let fields = unsafe { &*(ptr as *const PendingScriptFields) };
                (entity, fields.clone())
            })
            .collect();
        Self {
            store: world.get_resource::<ManagedScriptStore>().cloned(),
            pending,
        }
    }

    pub(super) fn stage_existing_native(
        &mut self,
        entity: Entity,
        script_name: String,
        enabled: bool,
    ) {
        let fields = match self
            .pending
            .iter_mut()
            .find(|(pending_entity, _)| *pending_entity == entity)
        {
            Some((_, fields)) => fields,
            None => {
                self.pending.push((entity, PendingScriptFields::default()));
                &mut self.pending.last_mut().expect("pending snapshot entry").1
            }
        };
        fields.insert_existing_native(script_name.clone());
        fields.set_enabled(&script_name, enabled);
    }

    pub(super) fn restore(&self, world: &mut acacia_ecs::World) {
        match self.store.clone() {
            Some(mut snapshot) => {
                let dead_entities = snapshot
                    .iter()
                    .map(|(entity, _, _)| entity)
                    .filter(|entity| !world.is_alive(*entity))
                    .collect::<std::collections::HashSet<_>>();
                for entity in dead_entities {
                    snapshot.remove_entity(entity);
                }
                let mut restored = ManagedScriptStore::new();
                restored.reconcile_reload_snapshot(&snapshot);
                world.insert_resource(restored);
            }
            None => {
                world.remove_resource::<ManagedScriptStore>();
            }
        }

        if self
            .pending
            .iter()
            .any(|(entity, _)| world.is_alive(*entity))
        {
            PendingScriptFields::register(world);
        }
        for (entity, saved) in &self.pending {
            if !world.is_alive(*entity) {
                continue;
            }
            let replaced_names = pending_retry_names_to_replace(world, *entity, saved);
            if let Some(current) = world.get_component_mut::<PendingScriptFields>(*entity) {
                for name in replaced_names {
                    current.remove(&name);
                }
                merge_pending_fields(current, saved);
            } else {
                world.add_component(*entity, saved.clone());
            }
        }
    }
}

fn pending_retry_names_to_replace(
    world: &acacia_ecs::World,
    entity: Entity,
    saved: &PendingScriptFields,
) -> Vec<String> {
    let Some(current) = world.get_component::<PendingScriptFields>(entity) else {
        return Vec::new();
    };
    let field_map = world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>();
    let saved_canonical_names = saved
        .scripts
        .keys()
        .map(|name| {
            field_map
                .and_then(|field_map| field_map.canonical_name_for_authored(name))
                .unwrap_or(name)
                .to_owned()
        })
        .collect::<std::collections::HashSet<_>>();

    current
        .scripts
        .keys()
        .filter(|name| {
            let canonical_name = field_map
                .and_then(|field_map| field_map.canonical_name_for_authored(name))
                .unwrap_or(name);
            saved_canonical_names.contains(canonical_name)
        })
        .cloned()
        .collect()
}

fn merge_pending_fields(current: &mut PendingScriptFields, saved: &PendingScriptFields) {
    let records = saved
        .scripts
        .iter()
        .map(|(name, bytes)| {
            (
                name.clone(),
                bytes.clone(),
                saved
                    .origin(name)
                    .unwrap_or(PendingScriptFieldOrigin::AuthoredToml),
                saved.is_enabled(name).unwrap_or(true),
            )
        })
        .collect::<Vec<_>>();
    for (name, bytes, origin, enabled) in records {
        match origin {
            PendingScriptFieldOrigin::AuthoredToml => {
                current.insert_authored_with_enabled(name, bytes, enabled);
            }
            PendingScriptFieldOrigin::MaterializedBlob => {
                current.insert_materialized_with_enabled(name, bytes, enabled);
            }
            PendingScriptFieldOrigin::ExistingNativeStorage => {
                current.insert_existing_native(name.clone());
                current.set_enabled(&name, enabled);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use acacia_scripting_core::dynamic_script_fields::DynamicFieldValue;
    use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
    use acacia_scripting_core::script_slot::ScriptSlot;
    use acacia_scripting_core::{ManagedScriptEntry, PendingScriptFieldOrigin};

    use super::*;

    #[test]
    fn restore_preserves_retry_data_and_neutralizes_handles() {
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let script_type = ScriptTypeId(7);
        let mut slot = ScriptSlot::new(GCHandle(41), entity_bits, CallbackMask::NONE);
        slot.enabled = 0;
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type,
                ManagedScriptEntry::new(slot, vec![1, 2, 3]),
                3,
            )
            .unwrap();
        store.dynamic_fields_mut(entity).unwrap().set(
            script_type.0,
            "Label".to_string(),
            DynamicFieldValue::binary(vec![9, 8]),
        );
        world.insert_resource(store);

        PendingScriptFields::register(&mut world);
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_with_enabled(
            "Game.Authored".to_string(),
            b"Speed = 3\n".to_vec(),
            true,
        );
        pending.insert_materialized_with_enabled(
            "Game.Materialized".to_string(),
            vec![4, 5],
            false,
        );
        world.add_component(entity, pending);

        let mut snapshot = ManagedScriptRetrySnapshot::capture(&world);
        snapshot.stage_existing_native(entity, "Game.Reload".to_string(), false);

        world.insert_resource(ManagedScriptStore::new());
        world.remove_component::<PendingScriptFields>(entity);
        let mut later = PendingScriptFields::default();
        later.insert_authored("Game.Later".to_string(), b"Value = 6\n".to_vec());
        world.add_component(entity, later);

        snapshot.restore(&mut world);

        let restored = world
            .resource::<ManagedScriptStore>()
            .get(entity, script_type)
            .unwrap();
        assert_eq!(restored.slot().gc_handle, 0);
        assert_eq!(restored.attachment_identity(), 0);
        assert!(!restored.slot().is_enabled());
        assert_eq!(restored.fixed_fields(), [1, 2, 3]);
        assert_eq!(
            world
                .resource::<ManagedScriptStore>()
                .dynamic_fields(entity)
                .unwrap()
                .get(script_type.0, "Label")
                .unwrap()
                .bytes,
            [9, 8]
        );

        let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
        assert_eq!(
            pending.origin("Game.Authored"),
            Some(PendingScriptFieldOrigin::AuthoredToml)
        );
        assert_eq!(pending.scripts["Game.Authored"], b"Speed = 3\n");
        assert_eq!(
            pending.origin("Game.Materialized"),
            Some(PendingScriptFieldOrigin::MaterializedBlob)
        );
        assert_eq!(pending.scripts["Game.Materialized"], [4, 5]);
        assert_eq!(pending.is_enabled("Game.Materialized"), Some(false));
        assert_eq!(
            pending.origin("Game.Reload"),
            Some(PendingScriptFieldOrigin::ExistingNativeStorage)
        );
        assert_eq!(pending.is_enabled("Game.Reload"), Some(false));
        assert!(pending.scripts.contains_key("Game.Later"));

        let mut replacement = ScriptSlot::new(GCHandle(99), entity_bits, CallbackMask::NONE);
        replacement.enabled = 1;
        assert!(world
            .resource_mut::<ManagedScriptStore>()
            .adopt_neutralized(entity, script_type, replacement, 3)
            .unwrap());
        assert!(!world
            .resource::<ManagedScriptStore>()
            .get(entity, script_type)
            .unwrap()
            .slot()
            .is_enabled());
    }

    #[test]
    fn restore_replaces_failed_alias_canonicalization_before_retry() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Mutex;

        const CURRENT_NAME: &str = "Game.Current";
        const LEGACY_NAME: &str = "Game.Legacy";
        const LATER_NAME: &str = "Game.Later";
        const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;
        static SUCCEED: AtomicBool = AtomicBool::new(false);
        static REQUEST_NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());

        unsafe extern "C" fn fake_enter(
            buf_ptr: *const u8,
            buf_len: i32,
            out_buf_ptr: *mut *mut u8,
            out_buf_len: *mut i32,
        ) -> i32 {
            let request = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
            let entity_bits = u64::from_le_bytes(request[0..8].try_into().unwrap());
            let name_len = u16::from_le_bytes(request[8..10].try_into().unwrap()) as usize;
            REQUEST_NAMES.lock().unwrap().push(
                std::str::from_utf8(&request[10..10 + name_len])
                    .unwrap()
                    .to_owned(),
            );
            if !SUCCEED.load(Ordering::SeqCst) {
                return 0;
            }

            let mut response = Box::new([0u8; 32]);
            response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
            response[8..16].copy_from_slice(
                &crate::pending_scripts::script_type_id_from_name(CURRENT_NAME).to_le_bytes(),
            );
            response[16..24].copy_from_slice(&1234u64.to_le_bytes());
            unsafe {
                *out_buf_ptr = Box::into_raw(response).cast::<u8>();
                *out_buf_len = 32;
            }
            1
        }

        unsafe extern "C" fn fake_free(ptr: *mut u8) {
            if !ptr.is_null() {
                unsafe {
                    drop(Box::from_raw(ptr.cast::<[u8; 32]>()));
                }
            }
        }

        unsafe extern "C" fn fake_transition() -> i32 {
            0
        }

        fn dispatch_scope(
            world: &mut acacia_ecs::World,
            callback: &mut dyn FnMut(&mut acacia_ecs::World),
        ) -> bool {
            callback(world);
            true
        }

        unsafe extern "C" fn accept_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
            use acacia_scripting_core::script_packet::{
                PacketHeader, PacketStatus, PacketView, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
            };

            let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
            let request = PacketView::decode_request(packet)
                .expect("valid retry dispatch request")
                .header();
            packet.fill(0);
            PacketHeader {
                opcode: request.opcode,
                flags: PACKET_FLAG_RESPONSE,
                status: PacketStatus::Ok,
                used_bytes: PACKET_HEADER_BYTES as u32,
                required_bytes: PACKET_HEADER_BYTES as u32,
                record_count: 0,
                records_offset: 0,
                payload_offset: 0,
                payload_length: 0,
                request_id: request.request_id,
                transaction_id: 0,
                storage_epoch: request.storage_epoch,
            }
            .encode(packet)
            .expect("encode retry dispatch response");
            u32::from(PacketStatus::Ok)
        }

        SUCCEED.store(false, Ordering::SeqCst);
        REQUEST_NAMES.lock().unwrap().clear();
        let mut world = acacia_ecs::World::new();
        world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            begin_generation: fake_transition,
            begin_exit: fake_transition,
            exit: fake_transition,
            free: fake_free,
            apply_project_renderer: None,
        });
        world.insert_resource(acacia_script_cs::dispatch::ScriptDispatchScope::new(
            dispatch_scope,
        ));
        let mut dispatcher = acacia_script_cs::dispatch::ScriptDispatcher::new();
        dispatcher.dispatch_packet = Some(accept_dispatch);
        world.insert_resource(dispatcher);
        world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
        world.insert_resource(
            acacia_scripting_core::managed_dispatch::ManagedDispatchState::default(),
        );
        world.insert_resource(ManagedScriptStore::new());

        let script_type = ScriptTypeId(crate::pending_scripts::script_type_id_from_name(
            CURRENT_NAME,
        ));
        let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
        script_types.register(
            script_type,
            CURRENT_NAME.to_owned(),
            TEST_LAYOUT_FINGERPRINT,
            CallbackMask::NONE,
        );
        world.insert_resource(script_types);

        let mut field_map = acacia_scripting_core::field_map::FieldMapResource::from_entries(vec![
            acacia_scripting_core::field_map::seal_script_layout_fingerprint(
                acacia_scripting_core::field_map::FieldBlobEntry {
                    type_id: script_type.0,
                    layout_fingerprint: 0,
                    network_schema_id: 0,
                    type_aliases: vec![crate::pending_scripts::script_type_id_from_name(
                        LEGACY_NAME,
                    )],
                    blob_size: 0,
                    blob_alignment: 1,
                    fields: vec![],
                    dynamic_fields: vec![],
                    default_blob: vec![],
                    dynamic_defaults: vec![],
                },
            )
            .expect("seal retry field-map fixture"),
        ]);
        field_map.register_name(CURRENT_NAME.to_owned(), script_type.0);
        world.insert_resource(field_map);

        let entity = world.spawn();
        PendingScriptFields::register(&mut world);
        let mut pending = PendingScriptFields::default();
        pending.insert_authored(LEGACY_NAME.to_owned(), b"Value = 7\n".to_vec());
        world.add_component(entity, pending);
        let snapshot = ManagedScriptRetrySnapshot::capture(&world);

        let first = crate::pending_scripts::attach_pending_managed_scripts_report(&mut world);
        assert_eq!(first.attached, 0);
        assert_eq!(first.failed, 1);
        let pending = world
            .get_component_mut::<PendingScriptFields>(entity)
            .unwrap();
        assert!(pending.scripts.contains_key(CURRENT_NAME));
        assert!(!pending.scripts.contains_key(LEGACY_NAME));
        pending.insert_authored(LATER_NAME.to_owned(), b"Value = 9\n".to_vec());

        snapshot.restore(&mut world);

        let pending = world
            .get_component_mut::<PendingScriptFields>(entity)
            .unwrap();
        assert!(pending.scripts.contains_key(LEGACY_NAME));
        assert!(!pending.scripts.contains_key(CURRENT_NAME));
        assert!(pending.scripts.contains_key(LATER_NAME));
        pending.remove(LATER_NAME);

        SUCCEED.store(true, Ordering::SeqCst);
        let second = crate::pending_scripts::attach_pending_managed_scripts_report(&mut world);

        assert_eq!(second.attached, 1);
        assert_eq!(second.failed, 0);
        assert_eq!(
            REQUEST_NAMES.lock().unwrap().as_slice(),
            [CURRENT_NAME, CURRENT_NAME]
        );
        assert!(world
            .resource::<ManagedScriptStore>()
            .contains(entity, script_type));
        assert!(world.get_component::<PendingScriptFields>(entity).is_none());
    }

    #[test]
    fn restore_prunes_retry_state_for_dead_entities() {
        let mut world = acacia_ecs::World::new();
        let entity = world.spawn();
        let script_type = ScriptTypeId(9);
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type,
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(51), entity_bits, CallbackMask::NONE),
                    Vec::new(),
                ),
                0,
            )
            .unwrap();
        world.insert_resource(store);
        PendingScriptFields::register(&mut world);
        let mut pending = PendingScriptFields::default();
        pending.insert_authored("Game.Dead".to_string(), Vec::new());
        world.add_component(entity, pending);
        let snapshot = ManagedScriptRetrySnapshot::capture(&world);

        assert!(world.despawn(entity));
        snapshot.restore(&mut world);

        assert!(!world
            .resource::<ManagedScriptStore>()
            .contains(entity, script_type));
    }
}
