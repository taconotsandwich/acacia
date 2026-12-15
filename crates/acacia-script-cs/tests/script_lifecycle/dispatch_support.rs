fn register_test_packages() {
    #[cfg(feature = "acacia-audio")]
    acacia_audio_ffi::register();
    #[cfg(feature = "acacia-behavior")]
    acacia_behavior_ffi::register();
    #[cfg(feature = "acacia-input")]
    acacia_input_ffi::register();
    #[cfg(feature = "acacia-window")]
    acacia_window_ffi::register();
    #[cfg(feature = "acacia-ui")]
    acacia_ui_ffi::register();
    #[cfg(feature = "acacia-terrain3d")]
    acacia_terrain3d_ffi::register();
    #[cfg(feature = "acacia-physics3d")]
    acacia_physics3d_ffi::register();
    #[cfg(feature = "acacia-networking")]
    acacia_net::ffi::register();
}

fn retain_managed_pinvoke_exports() {
    #[cfg(feature = "acacia-core")]
    {
        #[allow(unexpected_cfgs)]
        mod ffi_retain {
            include!("../../../../bindings/output/ffi_retain.rs");
        }

        ffi_retain::retain_generated_ffi_exports();
    }

    #[cfg(feature = "acacia-audio")]
    acacia_audio_ffi::retain_domain_ffi_exports();

    #[cfg(all(feature = "acacia-behavior", feature = "test-support"))]
    behavior_lifecycle::retain_exports();
    #[cfg(all(feature = "acacia-ui", feature = "test-support"))]
    ui_presentation::retain_exports();
    #[cfg(all(feature = "acacia-terrain3d", feature = "test-support"))]
    terrain::retain_exports();

    test_harness::retain_core_ffi_exports();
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
    assert_ne!(handle, 0, "CreateStartCounter must return a non-zero GCHandle");
    handle
}

#[cfg(feature = "dimension-3d")]
fn add_transform_3d(world: &mut World, entity: acacia_core::Entity) {
    world.register_component::<Transform3D>("Transform3D");
    world.add_component(entity, Transform3D::identity());
}

fn is_script_started(world: &mut World, entity: acacia_core::Entity, script_type_id: ScriptTypeId) -> bool {
    world.get_resource::<ManagedScriptStore>().is_some_and(|store| {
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
