fn retain_managed_pinvoke_exports() {
    #[cfg(feature = "acacia-audio")]
    acacia_audio_ffi::retain_domain_ffi_exports();

    #[cfg(feature = "acacia-behavior")]
    behavior_lifecycle::retain_exports();
    #[cfg(feature = "acacia-ui")]
    ui_presentation::retain_exports();
    #[cfg(feature = "acacia-terrain3d")]
    terrain::retain_exports();

    type FfiEntity = acacia_script_cs::types::FfiEntity;
    type FfiBool = acacia_script_cs::types::FfiBool;
    type FfiScriptTypeId = acacia_script_cs::types::FfiScriptTypeId;
    type FfiTransform3D = acacia_script_cs::types::FfiTransform3D;
    type FfiVec3 = acacia_script_cs::types::FfiVec3;
    type StatusCode = acacia_script_cs::StatusCode;
    use acacia_scripting_core::abi::{In, Out};

    // Sentinel probed by the managed NativeLibraryResolver to confirm this
    // process image carries the live FFI surface (the one whose
    // WORLD_CONTEXT the test binary's script_update sets). Without it the
    // resolver falls back to libacacia_net.dylib in target/debug/, whose
    // independent WORLD_CONTEXT is never set, and every FFI call that
    // needs the world returns "not alive."
    std::hint::black_box(
        acacia_script_cs::acacia_ffi_main_program_marker as extern "C" fn() -> u32,
    );
    std::hint::black_box(
        acacia_script_cs::acacia_get_last_error as unsafe extern "C" fn(*mut u8, i32) -> i32,
    );
    std::hint::black_box(acacia_script_cs::acacia_clear_error as extern "C" fn());
    std::hint::black_box(
        acacia_script_cs::ffi::entity::acacia_entity_is_alive
            as extern "C" fn(FfiEntity) -> FfiBool,
    );
    // `Require` names the entity in its exception message.
    std::hint::black_box(
        acacia_script_cs::ffi::name::acacia_entity_get_name
            as unsafe extern "C" fn(FfiEntity, *mut u8, i32) -> i32,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::component_probe::acacia_component_exists
            as extern "C" fn(FfiEntity, u32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node::acacia_node_get_dimension
            as extern "C" fn(FfiEntity, acacia_scripting_core::abi::Out<'_, u8>) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node::acacia_node_get_id
            as extern "C" fn(FfiEntity, acacia_scripting_core::abi::IdOut<'_>) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node::acacia_node_find_by_id
            as extern "C" fn(
                acacia_scripting_core::abi::IdIn<'_>,
                acacia_scripting_core::abi::Out<'_, FfiEntity>,
            ) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_get_transform_3d
            as extern "C" fn(FfiEntity, Out<'_, FfiTransform3D>) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_set_transform_3d
            as extern "C" fn(FfiEntity, In<'_, FfiTransform3D>) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_teleport_transform_3d
            as extern "C" fn(FfiEntity, In<'_, FfiTransform3D>) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_set_transform_3d_batch
            as unsafe extern "C" fn(
                *const FfiEntity,
                *const FfiTransform3D,
                *mut StatusCode,
                usize,
            ) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_get_position_3d
            as extern "C" fn(FfiEntity, Out<'_, FfiVec3>) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_set_position_3d
            as extern "C" fn(FfiEntity, In<'_, FfiVec3>) -> StatusCode,
    );
    // `Node.Reparent` reads world poses and wires the parent edge through these.
    std::hint::black_box(
        acacia_script_cs::ffi::transform3d::acacia_entity_get_global_transform_3d
            as extern "C" fn(FfiEntity, Out<'_, FfiTransform3D>) -> StatusCode,
    );
    // A 2D node's reparent keeps its world pose by writing it back as a local pose.
    #[cfg(feature = "dimension-2d")]
    {
        type FfiTransform2D = acacia_script_cs::types::FfiTransform2D;
        std::hint::black_box(
            acacia_script_cs::ffi::transform_2d::acacia_entity_get_global_transform_2d
                as extern "C" fn(FfiEntity, Out<'_, FfiTransform2D>) -> StatusCode,
        );
        std::hint::black_box(
            acacia_script_cs::ffi::transform_2d::acacia_entity_set_transform_2d
                as extern "C" fn(FfiEntity, In<'_, FfiTransform2D>) -> StatusCode,
        );
    }
    std::hint::black_box(
        acacia_script_cs::ffi::hierarchy::acacia_entity_set_parent
            as extern "C" fn(FfiEntity, FfiEntity) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::hierarchy::acacia_entity_get_parent
            as extern "C" fn(FfiEntity) -> FfiEntity,
    );
    // `Node.Enabled`'s setter, which the activity toggler calls from Update.
    std::hint::black_box(
        acacia_script_cs::ffi::active::acacia_entity_set_active
            as extern "C" fn(FfiEntity, FfiBool) -> StatusCode,
    );
    // `Node.Clone` copies the subtree through this one.
    std::hint::black_box(
        acacia_script_cs::ffi::node::acacia_node_clone
            as extern "C" fn(
                FfiEntity,
                FfiEntity,
                u8,
                f32,
                f32,
                f32,
                f32,
                f32,
                f32,
                f32,
                u8,
                acacia_scripting_core::abi::Out<'_, FfiEntity>,
            ) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::data_asset::acacia_data_load_ref
            as extern "C" fn(acacia_scripting_core::abi::IdIn<'_>) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node_asset::acacia_node_asset_load_ref
            as extern "C" fn(acacia_scripting_core::abi::IdIn<'_>) -> u64,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node_asset::acacia_node_asset_unload
            as extern "C" fn(u64) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node_asset::acacia_node_asset_root_dimension
            as extern "C" fn(u64, acacia_scripting_core::abi::Out<'_, u8>) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::node_asset::acacia_node_asset_instantiate
            as extern "C" fn(u64, acacia_scripting_core::FfiNodeSpawnOptions) -> FfiEntity,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::asset::acacia_handle_state as extern "C" fn(u64) -> u8,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::asset::acacia_handle_progress as extern "C" fn(u64) -> f32,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::asset::acacia_handle_error
            as unsafe extern "C" fn(u64, *mut u8, i32) -> i32,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_report_engine_access_fatal
            as unsafe extern "C" fn(u64, u64, u32, *const u8, i32),
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_exchange
            as unsafe extern "C" fn(*mut u8, u32) -> u32,
    );
    std::hint::black_box(
        acacia_scripting_ffi::ffi::script::acacia_script_fixed_blob_generation_address
            as unsafe extern "C" fn(*mut u64) -> StatusCode,
    );
    std::hint::black_box(
        acacia_scripting_ffi::ffi::script::acacia_script_fixed_blob_lookup
            as unsafe extern "C" fn(
                FfiEntity,
                FfiScriptTypeId,
                u64,
                *mut u64,
                *mut u32,
                *mut u64,
            ) -> StatusCode,
    );
    std::hint::black_box(
        acacia_scripting_ffi::ffi::script::acacia_script_fixed_fields_publish
            as unsafe extern "C" fn(*const u64, u32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_registration_begin
            as extern "C" fn() -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_registration_commit
            as extern "C" fn() -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_register_type
            as unsafe extern "C" fn(FfiScriptTypeId, u64, *const u8, i32, u16) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_set_execution_order
            as extern "C" fn(FfiScriptTypeId, i32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_set_required_components
            as unsafe extern "C" fn(FfiScriptTypeId, *const u64, i32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_set_lifecycle_descriptor
            as unsafe extern "C" fn(
                FfiScriptTypeId,
                u16,
                u8,
                *const u64,
                i32,
                *const u64,
                i32,
            ) -> StatusCode,
    );
    // Generated registration for networked scripts declares their network
    // contract and RPC methods through these exports.
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_register_network_contract
            as extern "C" fn(FfiScriptTypeId, u64) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_register_rpc
            as extern "C" fn(FfiScriptTypeId, u64, u64, u8, u8, u8) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_set_enabled
            as extern "C" fn(FfiEntity, FfiScriptTypeId, u64, FfiBool) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_field_map_load
            as unsafe extern "C" fn(*const u8, i32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::data_asset::acacia_data_register_type
            as unsafe extern "C" fn(u64, *const u8, i32) -> StatusCode,
    );
    // The managed batch loop brackets every Start/Update/FixedUpdate/LateUpdate
    // callback with a per-script command overlay via these exports.
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_overlay_begin as extern "C" fn(),
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_overlay_end as extern "C" fn(),
    );
    // Managed `ScriptLookup` (Get/TryGet/Require<TScript>) resolves sibling
    // scripts by reading their GC handles out of native managed-script storage
    // through this export.
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_collect_handles
            as unsafe extern "C" fn(FfiEntity, *mut u64, i32, *mut i32) -> StatusCode,
    );
}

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
                .get_by_id(script_type_id.0)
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
    ScriptTypeId(xxhash_rust::xxh64::xxh64(
        fully_qualified_name.as_bytes(),
        0,
    ))
}

#[cfg(any(feature = "dimension-3d", feature = "acacia-behavior"))]
fn add_script_field_blob(
    world: &mut World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    bytes: &[u8],
    align: usize,
) {
    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        script_type_id,
        bytes.len(),
        align,
        bytes.len(),
    );
    let slot = *world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type_id)
        .expect("managed script storage must already exist")
        .slot();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, bytes.to_vec()),
            bytes.len(),
        )
        .expect("managed script field storage must attach");
    bind_script_attachments(world, [(entity, script_type_id)]);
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
                    script_type_id: script_type_id.0,
                    attachment_identity: entry.attachment_identity(),
                    enabled: u8::from(acacia_scripting_core::managed_component::is_enabled(world, entity, script_type_id)),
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

/// Allocate a live managed StartCounter and return its GCHandle value.
///
/// Dispatch skips zero-handle slots by design (a neutralized placeholder —
/// e.g. a cloned slot awaiting its fresh managed shell — is never a live
/// instance), so tests that assert start-marking must back their slots with a
/// real managed object. The engine-ALC ScriptBridge sees the fixture-ALC
/// object as a foreign type and no-ops every callback, which is exactly what
/// these Rust-side bookkeeping tests need.
fn create_start_counter_handle(assembly_dll: &Path) -> u64 {
    // SAFETY: `CreateStartCounter` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let create_fn: extern "C" fn() -> u64 = unsafe {
        shared_host().runtime().get_function_pointer(
            assembly_dll,
            "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
            "CreateStartCounter",
        )
    }
    .expect("CreateStartCounter must be resolvable");
    let handle = create_fn();
    assert_ne!(
        handle, 0,
        "CreateStartCounter must return a non-zero GCHandle"
    );
    handle
}

#[cfg(feature = "dimension-3d")]
fn add_transform_3d(world: &mut World, entity: acacia_core::Entity) {
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.add_component(entity, LocalTransform3D::identity());
}

fn is_script_started(
    world: &mut World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
) -> bool {
    world
        .get_resource::<ManagedScriptStore>()
        .is_some_and(|store| {
            store
                .get(entity, script_type_id)
                .is_some_and(|entry| entry.slot().started != 0)
        })
}

fn has_script(world: &World, entity: acacia_core::Entity, script_type_id: ScriptTypeId) -> bool {
    world
        .get_resource::<ManagedScriptStore>()
        .is_some_and(|store| store.contains(entity, script_type_id))
}
