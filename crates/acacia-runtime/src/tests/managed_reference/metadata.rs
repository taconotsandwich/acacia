use super::*;

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_fixture_emits_complete_weaver_metadata() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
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
    assert!(
        scripts_dir
            .path()
            .join("ScriptPackageAssembly.dll")
            .is_file()
    );
    let field_map = acacia_scripting_core::field_map::load_named_field_map(scripts_dir.path())
        .expect("load aggregated entry and package metadata");
    let expected = field_map
        .get_by_name(PACKAGE_SCRIPT)
        .expect("package script in aggregated metadata");
    let expected_type_id = expected.type_id;
    let expected_layout_fingerprint = expected.layout_fingerprint;

    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    assert!(
        crate::setup_managed_play(&mut app, scripts_dir.path(), &[])
            .expect("run the single entry managed bootstrap")
    );

    {
        let script_types = app
            .world
            .resource::<acacia_scripting_core::script_type_map::ScriptTypeMap>();
        let registration = script_types
            .get(acacia_scripting_core::script_host::ScriptTypeId(
                expected_type_id,
            ))
            .expect("entry bootstrap must register the referenced package script");
        assert_eq!(registration.name, PACKAGE_SCRIPT);
        assert_eq!(registration.layout_fingerprint, expected_layout_fingerprint);
        let field_map = app
            .world
            .resource::<acacia_scripting_core::field_map::FieldMapResource>();
        let installed = field_map
            .get_by_name(PACKAGE_SCRIPT)
            .expect("installed paired metadata must retain the package script");
        assert_eq!(installed.layout_fingerprint, expected_layout_fingerprint);
    }

    crate::teardown_managed_play(&mut app.world).expect("shutdown managed play runtime");
}
