use super::test_support::*;
use super::*;
use acacia_binary::{Table, Value};
use acacia_script_fields::field_map::FieldMapResource;
use acacia_script_rs::{NativeScriptRegistry, register_script_components};
use std::sync::Arc;
use {acacia_script_fields::PendingScriptFields, acacia_scripting_core::ScriptTypeMap};

#[acacia_script_rs::script]
#[derive(Default, Clone)]
struct SnapshotNative {
    #[field]
    count: u32,
    #[field]
    label: String,
    #[field]
    weights: Vec<f32>,
}

fn native_registry(world: &mut World) -> (NativeScriptRegistry, acacia_ecs::ComponentTypeId) {
    let mut native = NativeScriptRegistry::new();
    native.register_linked(None).unwrap();
    register_script_components(world, &mut native).unwrap();
    let component = native
        .get(ScriptTypeId::from_name(
            "acacia_scripting_ffi::SnapshotNative",
        ))
        .unwrap()
        .component_type_id()
        .unwrap();
    (native, component)
}

#[test]
fn save_mixed_script_stores_and_reload_native_fields() {
    let mut world = setup_world();
    let registry = NodeComponentRegistry::new();
    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    let id = world.assign_id(entity);
    let managed_id = ScriptTypeId::from_name("Game.Managed");
    let metadata = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: managed_id.0,
        layout_fingerprint: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            replication: Default::default(),
            type_tag: 6,
            ecs_offset: 0,
            name: "count".into(),
        }],
        dynamic_fields: vec![],
        default_blob: vec![0; 4],
        dynamic_defaults: vec![],
    });
    let mut types = ScriptTypeMap::new();
    types.register(
        managed_id,
        "Game.Managed".into(),
        metadata.layout_fingerprint,
        CallbackMask::ALL,
    );
    types.register_field_blob(managed_id, 4, 4, 4);
    world.insert_resource(types);
    let mut fields = FieldMapResource::from_entries(vec![metadata]);
    fields.register_name("Game.Managed".into(), managed_id.0);
    world.insert_resource(fields);
    insert_managed_script(
        &mut world,
        entity,
        managed_id,
        7_u32.to_le_bytes().to_vec(),
        DynamicScriptFields::default(),
    );
    let (_, component) = native_registry(&mut world);
    world
        .add_boxed_component_by_id(
            entity,
            component,
            Box::new(SnapshotNative {
                count: 42,
                label: "running".into(),
                weights: vec![1.5, 2.5],
            }),
        )
        .unwrap();
    assert!(world.set_instance_enabled_by_id(entity, component, 0, false));
    let mut pending = PendingScriptFields::default();
    for (name, table) in [
        (
            "Game.Pending",
            Table::from_iter([("count".into(), Value::Integer(3))]),
        ),
        (
            "acacia_scripting_ffi::SnapshotNative",
            Table::from_iter([
                ("count".into(), Value::Integer(1)),
                ("future".into(), Value::String("preserved".into())),
            ]),
        ),
    ] {
        pending.insert_authored_fields(
            name.into(),
            acacia_binary::binary_value::encode_table(&table).unwrap(),
        );
    }
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);
    let saved = save_node(
        &world,
        &registry,
        Uuid::new_v4(),
        "Mixed scripts",
        &[entity],
    )
    .unwrap();
    let scripts = &saved.nodes[0].scripts;
    assert_eq!(scripts.len(), 3);
    assert_eq!(scripts["Game.Managed"]["count"].as_integer(), Some(7));
    assert_eq!(scripts["Game.Pending"]["count"].as_integer(), Some(3));
    let native = scripts["acacia_scripting_ffi::SnapshotNative"]
        .as_table()
        .unwrap();
    assert_eq!(native["count"].as_integer(), Some(42));
    assert_eq!(native["label"].as_str(), Some("running"));
    assert_eq!(
        native["weights"].as_array().unwrap(),
        &[Value::Float(1.5), Value::Float(2.5)]
    );
    assert_eq!(native["future"].as_str(), Some("preserved"));
    assert!(!acacia_node::component_table_enabled(native));

    let mut loaded = setup_world();
    loaded.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    acacia_node::load::load_node(&mut loaded, &registry, &to_toml_string(&saved).unwrap()).unwrap();
    let entity = loaded.lookup_by_id(id).unwrap();
    let (native_registry, component) = native_registry(&mut loaded);
    let entry = native_registry
        .get(ScriptTypeId::from_name(
            "acacia_scripting_ffi::SnapshotNative",
        ))
        .unwrap();
    let value = {
        let pending = loaded.get_component::<PendingScriptFields>(entity).unwrap();
        (entry.field_access().unwrap().prepare)(
            &loaded,
            None,
            component,
            &pending.scripts["acacia_scripting_ffi::SnapshotNative"],
        )
        .unwrap()
    };
    loaded
        .add_boxed_component_by_id(entity, component, value)
        .unwrap();
    assert!(loaded.set_instance_enabled_by_id(entity, component, 0, false));
    let resaved = save_node(
        &loaded,
        &registry,
        saved.header.id,
        "Mixed scripts",
        &[entity],
    )
    .unwrap();
    assert_eq!(resaved.nodes[0].scripts, saved.nodes[0].scripts);
}

#[test]
fn save_rejects_native_capture_errors_and_duplicate_fields() {
    for duplicate in [false, true] {
        let mut world = setup_world();
        let entity = spawn_3d(&mut world, LocalTransform3D::default());
        world.assign_id(entity);
        let (_, component) = native_registry(&mut world);
        world
            .add_boxed_component_by_id(entity, component, Box::new(SnapshotNative::default()))
            .unwrap();
        world
            .resource_mut::<acacia_script_fields::native_script_fields::NativeScriptFieldReaders>()
            .0
            .get_mut(&component)
            .unwrap()
            .capture = Arc::new(move |_, _, _| {
            if duplicate {
                Ok(vec![
                    ("count".into(), acacia_binary::Value::Integer(1)),
                    ("count".into(), acacia_binary::Value::Integer(2)),
                ])
            } else {
                Err("capture fault".into())
            }
        });
        let error = save_node(
            &world,
            &NodeComponentRegistry::new(),
            Uuid::new_v4(),
            "Invalid capture",
            &[entity],
        )
        .unwrap_err();
        assert!(
            matches!(error, NodeError::ScriptStorage { script, message, .. }
            if script == "acacia_scripting_ffi::SnapshotNative" && message.contains(if duplicate { "duplicate" } else { "capture fault" }))
        );
    }
}

#[acacia_script_rs::script]
#[derive(Default, Clone)]
struct RenamedNative {
    #[field(formerly_named("old_count"))]
    count: u32,
}

#[test]
fn save_keeps_only_the_current_key_of_a_renamed_native_field() {
    let mut world = setup_world();
    let entity = spawn_3d(&mut world, LocalTransform3D::default());
    world.assign_id(entity);
    let (native, _) = native_registry(&mut world);
    let component = native
        .get(ScriptTypeId::from_name(
            "acacia_scripting_ffi::RenamedNative",
        ))
        .unwrap()
        .component_type_id()
        .unwrap();
    world
        .add_boxed_component_by_id(entity, component, Box::new(RenamedNative { count: 42 }))
        .unwrap();
    let authored = Table::from_iter([
        ("old_count".into(), Value::Integer(1)),
        ("future".into(), Value::String("preserved".into())),
    ]);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        "acacia_scripting_ffi::RenamedNative".into(),
        acacia_binary::binary_value::encode_table(&authored).unwrap(),
    );
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);
    let saved = save_node(
        &world,
        &NodeComponentRegistry::new(),
        Uuid::new_v4(),
        "Renamed native",
        &[entity],
    )
    .unwrap();
    let native = saved.nodes[0].scripts["acacia_scripting_ffi::RenamedNative"]
        .as_table()
        .unwrap();
    assert_eq!(native["count"].as_integer(), Some(42));
    assert_eq!(native["future"].as_str(), Some("preserved"));
    assert!(
        !native.contains_key("old_count"),
        "the former key moves to the current one, which the live value wins"
    );
}
