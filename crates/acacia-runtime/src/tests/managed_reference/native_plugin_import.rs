use super::*;

const SCRIPT_NAME: &str = "ScriptTestAssembly.NativePluginImportProbe";

fn probe_field(
    app: &acacia_app::App,
    entity: acacia_core::Entity,
    layout: &acacia_script_fields::field_map::FieldBlobEntry,
    field: &str,
) -> i32 {
    let store = app.world.resource::<acacia_scripting_core::ManagedScriptStore>();
    let entry = store
        .get(
            entity,
            acacia_scripting_core::ScriptTypeId::from_raw_unchecked(layout.type_id),
        )
        .expect("NativePluginImportProbe managed storage");
    let offset = usize::from(
        layout
            .fields
            .iter()
            .find(|candidate| candidate.name == field)
            .unwrap_or_else(|| panic!("missing {field} field metadata"))
            .ecs_offset,
    );
    i32::from_le_bytes(entry.fixed_fields()[offset..offset + 4].try_into().unwrap())
}

/// Editor Play loads native plugins before it starts C#, so the host has to
/// tell C# about plugins that were already resident when it came up. The import
/// has to keep working across a full reload, which replaces the game assembly and
/// with it the assembly's import resolver.
#[test]
fn managed_play_imports_a_plugin_loaded_before_scripting() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    crate::retain_managed_pinvoke_exports();
    let plugin = super::super::native_plugins::build_fixture();
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_script_fields::field_map::load_named_field_map(scripts_dir.path()).unwrap();
    let layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("NativePluginImportProbe metadata")
        .clone();

    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        SCRIPT_NAME.to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let file = acacia_node::file::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "native-plugin-import".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: vec![acacia_node::file::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "NativePluginImport".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts,
            refs: acacia_node::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };

    let mut app = acacia_app::App::new();
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    app.load_dylib_plugin("test_plugin", &plugin)
        .expect("load the plugin before scripting, as editor Play does");
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::components::load_node_file(&mut app.world, &registry, &file).unwrap();
    let source = load.root_entities[0];
    crate::managed_scripts::test_support::start_managed_play(&mut app, scripts_dir.path());

    assert_eq!(
        probe_field(&app, source, &layout, "Sum"),
        5,
        "Awake should have called the plugin's add(2, 3)"
    );
    assert_eq!(
        probe_field(&app, source, &layout, "GeneratedValue"),
        2,
        "Awake should have reached the plugin through its generated bindings"
    );
    assert_eq!(
        probe_field(&app, source, &layout, "ErrorRead"),
        1,
        "PluginError should read what the plugin reported"
    );
    assert_eq!(
        probe_field(&app, source, &layout, "MismatchRefused"),
        1,
        "the import resolver should refuse bindings whose signature the plugin doesn't export"
    );

    crate::reload_managed_play(&mut app).unwrap();
    let clone = app
        .world
        .clone_entity_recursive(source, None)
        .expect("clone the probe after the reload");
    let attach = attach_pending_managed_scripts_report(&mut app.world);
    assert_eq!((attach.attached, attach.failed), (1, 0));
    assert_eq!(
        probe_field(&app, clone, &layout, "Sum"),
        5,
        "the reloaded assembly's Awake should reach the plugin too"
    );
    assert_eq!(probe_field(&app, clone, &layout, "ErrorRead"), 1);
    assert_eq!(probe_field(&app, clone, &layout, "MismatchRefused"), 1);

    crate::teardown_managed_play(&mut app.world).unwrap();
}

/// A packaged player reaches the game assembly through hostfxr by its path, and
/// the CLR gives that assembly a load context of its own, with its own copy of
/// the engine and so of the import resolver's table. Hooks resolved through the
/// engine DLL fill a different copy, and the game's imports never see the plugin.
#[test]
fn player_imports_reach_plugins_through_the_game_assembly() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    crate::retain_managed_pinvoke_exports();
    let plugin = super::super::native_plugins::build_fixture();
    let scripts_dir = build_managed_reference_scripts().path();
    let assembly = scripts_dir.join("ScriptTestAssembly.dll");
    let engine_dll = scripts_dir.join("Acacia.Engine.dll");
    let host = crate::coreclr_host::shared_coreclr_host(
        &scripts_dir.join("ScriptTestAssembly.runtimeconfig.json"),
        acacia_script_cs::hosting::abi::ManagedHostKind::Editor,
    )
    .expect("start CoreCLR");
    // SAFETY: `AddFromHost` is `[UnmanagedCallersOnly] int (int, int)`, and it
    // turns a failed import into a value, so any arguments are sound.
    let add_from_host: extern "C" fn(i32, i32) -> i32 = unsafe {
        host.runtime().get_function_pointer(
            &assembly,
            "ScriptTestAssembly.NativePluginImportProbe, ScriptTestAssembly",
            "AddFromHost",
        )
    }
    .expect("resolve AddFromHost");

    let mut app = acacia_app::App::new();
    app.load_dylib_plugin("test_plugin_player_context", &plugin)
        .expect("load the plugin before scripting, as a player does");

    crate::managed_scripts::connect_coreclr_plugin_imports(&mut app, host, &engine_dll)
        .expect("connect through the engine DLL");
    assert_eq!(
        add_from_host(2, 3),
        i32::MIN,
        "hooks from the engine DLL's load context should not reach the game assembly"
    );

    crate::managed_scripts::connect_coreclr_plugin_imports(&mut app, host, &assembly)
        .expect("connect through the game assembly");
    assert_eq!(
        add_from_host(2, 3),
        5,
        "hooks from the game assembly's load context should reach its imports"
    );
}
