use super::foreign::{field_offset, i32_at};
use super::*;

/// `GenericReferenceScript.StoredStacks`: the stacks the first Awake stores.
#[cfg(not(target_arch = "wasm32"))]
const STORED_STACKS: i32 = 3;
#[cfg(not(target_arch = "wasm32"))]
const SCRIPT: &str = "ScriptTestAssembly.GenericReferenceScript";
/// The closed name of `Burn<T>` that `[Reference] IEffect<Fire>` holds.
#[cfg(not(target_arch = "wasm32"))]
const BURN: &str = "ScriptTestAssembly.Burn<ScriptTestAssembly.Fire>";

/// A `[Reference] IEffect<Fire>` script field holds `Burn<Fire>`, a generic implementation whose
/// type argument comes from the field's type. The field map names it by its closed canonical
/// name, and it round-trips through a saved and packed node as that type.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_reference_holds_a_generic_implementation_closed_from_the_field_type() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let field_map = acacia_script_fields::field_map::load_named_field_map(scripts_dir.path())
        .expect("load ScriptTestAssembly metadata with a generic reference implementation");
    let script_layout = field_map.get_by_name(SCRIPT).expect("script metadata").clone();
    let burn_layout = field_map
        .reference_type_by_name(BURN)
        .expect("the closed generic implementation")
        .field_blob
        .clone();
    assert_eq!(burn_layout.type_id, xxhash_rust::xxh64::xxh64(BURN.as_bytes(), 0));

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    app.world.insert_resource(field_map);
    let registry = acacia_node::NodeComponentRegistry::new();
    let load = acacia_node::load::components::load_node_file(
        &mut app.world,
        &registry,
        &script_node_file(SCRIPT, "GenericReference"),
    )
    .expect("load generic reference node");
    let source = load.root_entities[0];
    assert!(crate::setup_managed_play(&mut app, scripts_dir.path(), &[]).expect("initialize managed play runtime"));
    let state = |world: &acacia_ecs::World, entity| {
        let store = world.resource::<acacia_scripting_core::ManagedScriptStore>();
        let entry = store
            .get(
                entity,
                acacia_scripting_core::ScriptTypeId::from_raw_unchecked(script_layout.type_id),
            )
            .expect("GenericReferenceScript managed storage");
        let fixed = entry.fixed_fields();
        let read = |name: &str| i32_at(fixed, field_offset(&script_layout, name));
        (read("ObservedStacks"), read("AwakeCount"))
    };
    assert_eq!(state(&app.world, source), (STORED_STACKS, 1));

    let saved = acacia_node::save_node(
        &app.world,
        &registry,
        uuid::Uuid::new_v4(),
        "generic-reference-round-trip",
        &[source],
    )
    .expect("save live generic reference node");
    let refs = &saved.nodes[0].refs;
    assert_eq!(refs.len(), 1);
    let (_, entry) = refs.entries().next().expect("one saved reference");
    assert_eq!(entry.type_id(), burn_layout.type_id);
    assert_eq!(
        i32_at(entry.fixed(), field_offset(&burn_layout, "Stacks")),
        STORED_STACKS
    );
    let packed = acacia_node::binary::write::write_binary(&saved).expect("pack generic reference node");
    let packed = acacia_node::binary::read::read_binary(&packed).expect("read packed node");

    let round_trip = acacia_node::instantiate_node_file(&mut app.world, &registry, &packed, None)
        .expect("instantiate saved generic reference node");
    let attach = attach_pending_managed_scripts_report(&mut app.world);
    assert_eq!((attach.attached, attach.failed), (1, 0));
    let reloaded = round_trip.root_entities[0];
    assert_eq!(state(&app.world, reloaded), (STORED_STACKS, 2));

    for entity in [source, reloaded] {
        assert!(app.world.despawn(entity));
    }
    assert_eq!(
        crate::teardown_managed_play(&mut app.world).expect("shutdown managed play runtime"),
        0
    );
}

/// A node file of one node named `name` that holds a default `script`.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn script_node_file(script: &str, name: &str) -> acacia_node::file::NodeFile {
    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        script.to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    acacia_node::file::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: name.to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: vec![acacia_node::file::NodeData {
            id: uuid::Uuid::new_v4(),
            name: name.into(),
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
    }
}
