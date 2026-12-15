use super::*;

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_fixture_emits_complete_weaver_metadata() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_script_fields::field_map::load_named_field_map(scripts_dir.path())
        .expect("load paired Weaver metadata from the exact copied woven fixture");
    assert!(
        field_map
            .get_by_name("ScriptTestAssembly.ReferenceLifecycleScript")
            .is_some()
    );
    assert!(
        field_map
            .reference_type_by_name("ScriptTestAssembly.LifecycleReference")
            .is_some()
    );
    assert!(
        field_map
            .get_by_name("ScriptPackageAssembly.ReferencedPackageScript")
            .is_some()
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn entry_bootstrap_registers_referenced_package_script_in_one_metadata_set() {
    const PACKAGE_SCRIPT: &str = "ScriptPackageAssembly.ReferencedPackageScript";

    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    assert!(
        scripts_dir
            .path()
            .join("ScriptTestAssembly.runtimeconfig.json")
            .is_file()
    );
    assert!(
        !scripts_dir
            .path()
            .join("ScriptPackageAssembly.runtimeconfig.json")
            .exists()
    );
    assert!(scripts_dir.path().join("ScriptPackageAssembly.dll").is_file());
    let field_map = acacia_script_fields::field_map::load_named_field_map(scripts_dir.path())
        .expect("load aggregated entry and package metadata");
    let expected = field_map
        .get_by_name(PACKAGE_SCRIPT)
        .expect("package script in aggregated metadata");
    let expected_type_id = expected.type_id;
    let expected_layout_fingerprint = expected.layout_fingerprint;

    let mut app = acacia_app::App::new();
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    assert!(
        crate::setup_managed_play(&mut app, scripts_dir.path(), &[]).expect("run the single entry managed bootstrap")
    );

    {
        let script_types = app
            .world
            .resource::<acacia_scripting_core::script_type_map::ScriptTypeMap>();
        let registration = script_types
            .get(acacia_scripting_core::script_host::ScriptTypeId::from_raw_unchecked(
                expected_type_id,
            ))
            .expect("entry bootstrap must register the referenced package script");
        assert_eq!(registration.name, PACKAGE_SCRIPT);
        assert_eq!(registration.layout_fingerprint, expected_layout_fingerprint);
        let field_map = app
            .world
            .resource::<acacia_script_fields::field_map::FieldMapResource>();
        let installed = field_map
            .get_by_name(PACKAGE_SCRIPT)
            .expect("installed paired metadata must retain the package script");
        assert_eq!(installed.layout_fingerprint, expected_layout_fingerprint);
    }

    crate::teardown_managed_play(&mut app.world).expect("shutdown managed play runtime");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_shutdown_releases_world_context_and_allows_another_session() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();

    for _ in 0..2 {
        let mut app = acacia_app::App::new();
        crate::package_ffi::register();
        app.add_plugin(acacia_script_cs::ScriptingPlugin);
        app.world.insert_resource(
            acacia_script_fields::field_map::load_named_field_map(scripts_dir.path()).expect("load fixture metadata"),
        );
        assert!(crate::setup_managed_play(&mut app, scripts_dir.path(), &[]).expect("start managed play"));
        assert!(crate::managed_play_is_loaded(&app.world));
        assert!(acacia_script_cs::ffi::world_ptr::with_world(|_| ()).is_none());
        assert_eq!(
            gameplay_zone_binding_status(&mut app.world),
            acacia_script_cs::StatusCode::Ok,
            "the loaded gameplay fixture must register its zone schema"
        );

        assert_eq!(
            crate::teardown_managed_play(&mut app.world).expect("unload gameplay and unregister its zone declarations"),
            0
        );

        assert!(!crate::managed_play_is_loaded(&app.world));
        assert!(acacia_script_cs::ffi::world_ptr::with_world(|_| ()).is_none());
        assert_eq!(
            gameplay_zone_binding_status(&mut app.world),
            acacia_script_cs::StatusCode::NotReady,
            "assembly shutdown must unregister the gameplay zone schema"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn gameplay_zone_binding_status(world: &mut acacia_ecs::World) -> acacia_script_cs::StatusCode {
    use acacia_ffi_abi::Out;
    use acacia_script_cs::ffi::zone_schema::{acacia_zone_registry_bind, acacia_zone_type_release};

    acacia_script_cs::ffi::world_ptr::enter_world(world, |_| {
        let name = b"acacia.tests.GameplayShutdownOverride";
        let mut binding = 0;
        // SAFETY: name is a live UTF-8 byte span, and Out exclusively borrows the binding slot.
        let status = unsafe {
            acacia_zone_registry_bind(
                name.as_ptr(),
                u32::try_from(name.len()).expect("fixture type name fits the ABI"),
                Out::from(&mut binding),
            )
        };
        if status == acacia_script_cs::StatusCode::Ok {
            assert_ne!(binding, 0);
            assert_eq!(acacia_zone_type_release(binding), acacia_script_cs::StatusCode::Ok);
        }
        status
    })
    .expect("query the fixture zone schema inside its live world")
}
