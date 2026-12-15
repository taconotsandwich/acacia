fn register_script_type(
    world: &mut World,
    script_type_id: ScriptTypeId,
    name: &str,
    mask: CallbackMask,
) {
    if world.get_resource::<ScriptTypeMap>().is_none() {
        world.insert_resource(ScriptTypeMap::new());
    }
    if world.get_resource::<ManagedScriptStore>().is_none() {
        world.insert_resource(ManagedScriptStore::new());
    }
    let layout_fingerprint = world
        .get_resource::<FieldMapResource>()
        .and_then(|field_map| {
            field_map
                .get_by_id(script_type_id.value())
                .map(|entry| entry.layout_fingerprint)
        })
        // Only synthetic fieldless bookkeeping tests omit shipped metadata;
        // production registration has no fingerprint fallback.
        .unwrap_or(TEST_LAYOUT_FINGERPRINT);
    world.resource_mut::<ScriptTypeMap>().register(
        script_type_id,
        name.to_owned(),
        layout_fingerprint,
        mask,
    );
}

fn add_script_slot(
    world: &mut World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    gc_handle: u64,
    mask: CallbackMask,
    started: bool,
    enabled: bool,
) {
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    let mut slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits, mask);
    slot.started = if started { 1 } else { 0 };
    let fixed_size = world
        .resource::<ScriptTypeMap>()
        .field_blob_size(script_type_id);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, vec![0; fixed_size]),
            fixed_size,
        )
        .expect("managed script storage must attach");
    acacia_scripting_core::managed_component::attach(world, entity, script_type_id, enabled);
}

/// The script type id the generated managed bootstrap computes for a
/// fully-qualified script type name: xxh64 over the UTF-8 name, seed 0.
///
fn managed_script_type_id(fully_qualified_name: &str) -> ScriptTypeId {
    ScriptTypeId::from_raw_unchecked(xxhash_rust::xxh64::xxh64(
        fully_qualified_name.as_bytes(),
        0,
    ))
}

fn bind_script_attachments(
    world: &mut World,
    scripts: impl IntoIterator<Item = (acacia_core::Entity, ScriptTypeId)>,
) {
    let entries = {
        let store = world.resource::<ManagedScriptStore>();
        scripts
            .into_iter()
            .map(|(entity, script_type_id)| {
                let entry = store
                    .get(entity, script_type_id)
                    .expect("managed script storage must be present before binding");
                assert_ne!(entry.slot().gc_handle, 0);
                assert_ne!(entry.attachment_identity(), 0);
                acacia_scripting_core::script_packet::DispatchAttachmentEntry {
                    gc_handle: entry.slot().gc_handle,
                    entity_bits: entry.slot().entity_bits,
                    script_type_id: script_type_id.value(),
                    attachment_identity: entry.attachment_identity(),
                    enabled: u8::from(acacia_scripting_core::managed_component::is_enabled(world, entity, script_type_id)),
                    fixed_blob: entry.fixed_fields_slot().into(),
                }
            })
            .collect::<Vec<_>>()
    };
    if entries.is_empty() {
        return;
    }
    acacia_script_cs::ffi::world_ptr::enter_world(world, |scope| {
        scope.with_mut(|world| {
            assert!(
                acacia_scripting_core::managed_dispatch::dispatch_controls(
                    world,
                    &[
                        acacia_scripting_core::managed_dispatch::DispatchControlBatch::Attachments {
                            entries,
                        }
                    ],
                ),
                "managed attachment binding must dispatch"
            );
        });
    })
    .expect("no world is bound");
}
