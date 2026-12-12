use super::*;
use crate::error::NodeError;
use crate::file::{
    component_storage_key, encode_component_payload, NodeData, NodeFile, NodeHeader,
};
use crate::operation::NodeLoadOpState;
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};
#[cfg(feature = "dimension-3d")]
use crate::save::to_toml_string;
use acacia_api_desc::FieldType;
use acacia_app::App;
#[cfg(feature = "console")]
use acacia_console::{CommandRegistry, CommandResult};
use acacia_core::{AssetId, ComponentTypeId};
#[cfg(feature = "dimension-3d")]
use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::layers::RenderLayers;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
#[cfg(feature = "dimension-3d")]
use acacia_ecs::World;
use acacia_loader::{AssetLoaderPlugin, AssetServer};
use alloc::sync::Arc;
#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
struct CustomComponent {
    value: f32,
}

#[cfg(feature = "dimension-3d")]
#[test]
fn node_plugin_full_round_trip() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);

    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");

    {
        let registry = app.world.resource_mut::<NodeComponentRegistry>();
        registry.register_with_fields::<CustomComponent>(
            "CustomComponent",
            vec![acacia_api_desc::field_descriptor!(
                "value",
                "Value",
                FieldType::F32
            )],
        );
    }
    app.world
        .register_component::<CustomComponent>("CustomComponent");

    let root = app.world.spawn();
    app.world.assign_id(root);
    app.world.add_component(root, NodeDimension::D3);
    app.world.add_component(
        root,
        LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    app.world
        .add_component(root, CustomComponent { value: 42.0 });

    let child = app.world.spawn();
    app.world.assign_id(child);
    app.world.add_component(child, NodeDimension::D3);
    app.world.add_component(
        child,
        LocalTransform3D {
            position: Vec3::new(4.0, 5.0, 6.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    app.world.set_parent(child, root);

    let node_file_id = Uuid::new_v4();
    let tree = save_world_node(&app.world, node_file_id, "Plugin Test", &[root, child]).unwrap();
    let toml_str = to_toml_string(&tree).unwrap();

    let mut app2 = App::new();
    app2.add_plugin(NodePlugin);
    app2.world.register_component::<Parent>("Parent");
    app2.world.register_component::<Children>("Children");
    {
        let registry = app2.world.resource_mut::<NodeComponentRegistry>();
        registry.register_with_fields::<CustomComponent>(
            "CustomComponent",
            vec![acacia_api_desc::field_descriptor!(
                "value",
                "Value",
                FieldType::F32
            )],
        );
    }
    app2.world
        .register_component::<CustomComponent>("CustomComponent");

    let result = load_node_into_world(&mut app2.world, &toml_str).unwrap();

    assert_eq!(result.all_entities.len(), 2);
    assert_eq!(result.node_name, "Plugin Test");

    let root_uuid = app.world.get_entity_id(root).unwrap();
    let loaded_root = app2.world.lookup_by_id(root_uuid).unwrap();
    let custom = app2
        .world
        .get_component::<CustomComponent>(loaded_root)
        .unwrap();
    assert_eq!(custom.value, 42.0);
}

#[test]
fn node_plugin_registers_node_asset_loader() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);

    let id = acacia_core::AssetId::new();
    let node_file_id = Uuid::new_v4();
    let node_id = Uuid::new_v4();
    // The loader registration is dimension-independent; use whatever root
    // dimension the built engine can validate so the asset parses everywhere.
    #[cfg(feature = "dimension-3d")]
    let dimension = "3d";
    #[cfg(not(feature = "dimension-3d"))]
    let dimension = "general";
    let toml = format!(
        r#"[node_file]
id = "{node_file_id}"
name = "Plugin Asset"
format_version = {NODE_FORMAT}

[[node]]
id = "{node_id}"
name = "Root"
dimension = "{dimension}"
"#
    );

    let node_file = crate::parse_node_file(&toml).unwrap();
    let payload = crate::binary::write_binary(&node_file).unwrap();
    let handle = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<crate::NodeAsset>(id, &payload);

    assert_eq!(handle.state(), acacia_core::AssetState::Loaded);
    assert_eq!(handle.get().unwrap().0.header.name, "Plugin Asset");
}

#[test]
fn loaded_node_registry_default() {
    let manager = LoadedNodeRegistry::new();
    assert!(manager.operations().is_empty());
    assert!(manager.loaded_nodes().is_empty());
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn create_node_3d_has_3d_transforms_and_marker() {
    let mut world = World::new();
    let entity = create_node(&mut world, NodeDimension::D3);

    assert_eq!(node_dimension(&world, entity), Some(NodeDimension::D3));
    assert!(world.get_component::<NodeMarker>(entity).is_some());
    assert!(world.get_component::<LocalTransform3D>(entity).is_some());
    assert!(world.get_component::<GlobalTransform3D>(entity).is_some());
    assert!(world.get_component::<LocalTransform2D>(entity).is_none());
    assert!(world.get_component::<GlobalTransform2D>(entity).is_none());
    assert!(world.get_component::<RenderLayers>(entity).is_some());
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn create_node_2d_has_2d_transforms_and_marker() {
    let mut world = World::new();
    let entity = create_node(&mut world, NodeDimension::D2);

    assert_eq!(node_dimension(&world, entity), Some(NodeDimension::D2));
    assert!(world.get_component::<NodeMarker>(entity).is_some());
    assert!(world.get_component::<LocalTransform2D>(entity).is_some());
    assert!(world.get_component::<GlobalTransform2D>(entity).is_some());
    assert!(world.get_component::<LocalTransform3D>(entity).is_none());
    assert!(world.get_component::<GlobalTransform3D>(entity).is_none());
    assert!(world.get_component::<RenderLayers>(entity).is_some());
}

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn create_node_general_has_no_transforms_and_marker() {
    let mut world = World::new();
    let entity = create_node(&mut world, NodeDimension::General);

    assert_eq!(node_dimension(&world, entity), Some(NodeDimension::General));
    assert!(world.get_component::<NodeMarker>(entity).is_some());
    // A general node carries no transform component of any kind, forever.
    assert!(world.get_component::<LocalTransform3D>(entity).is_none());
    assert!(world.get_component::<GlobalTransform3D>(entity).is_none());
    assert!(world.get_component::<LocalTransform2D>(entity).is_none());
    assert!(world.get_component::<GlobalTransform2D>(entity).is_none());
    assert!(world.get_component::<RenderLayers>(entity).is_some());
}

#[test]
fn node_dimension_code_round_trips() {
    for dimension in [NodeDimension::General, NodeDimension::D2, NodeDimension::D3] {
        assert_eq!(NodeDimension::from_u8(dimension.as_u8()), Some(dimension));
    }
    assert_eq!(NodeDimension::from_u8(3), None);
}

/// A general node parents, and hangs off, a node of any kind; a 2D and a 3D
/// node never parent each other. The scripting parent guard answers through
/// the hook the runtime installs, so it gives the same answer as the rule.
#[cfg(all(
    feature = "scripting",
    feature = "dimension-2d",
    feature = "dimension-3d"
))]
#[test]
fn scripting_parent_guard_follows_the_node_edge_rule() {
    use NodeDimension::{General, D2, D3};

    let mut world = World::new();
    ensure_node_runtime(&mut world);
    let nodes = [General, D2, D3].map(|kind| (kind, create_node(&mut world, kind)));
    for (child_kind, child) in nodes {
        for (parent_kind, parent) in nodes {
            let expected = !matches!((child_kind, parent_kind), (D2, D3) | (D3, D2));
            assert_eq!(
                validate_dimension_edge_kinds(child_kind, parent_kind).is_ok(),
                expected,
                "rule: {child_kind:?} under {parent_kind:?}"
            );
            assert_eq!(
                acacia_script_fields::node_guard::edge_allowed(&world, child, parent),
                expected,
                "scripting guard: {child_kind:?} under {parent_kind:?}"
            );
        }
    }
}

fn temp_node_path(name: &str) -> std::path::PathBuf {
    let mut path = std::env::temp_dir();
    path.push(format!(
        "acacia_node_test_{}_{}.acacia",
        name,
        Uuid::new_v4()
    ));
    path
}

fn minimal_node_file(name: &str) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: name.to_string(),
            format_version: crate::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some(NodeDimension::D3.as_serialized_key().into()),
            #[cfg(feature = "dimension-3d")]
            transform_3d: Some(Default::default()),
            #[cfg(feature = "dimension-2d")]
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: crate::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    }
}

#[cfg(feature = "dimension-3d")]
#[test]
fn load_node_async_returns_operation() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);

    let path = temp_node_path("async_returns_operation");
    let tree = minimal_node_file("Async Test");
    std::fs::write(&path, crate::binary::write_binary(&tree).unwrap()).unwrap();

    let op = load_node_async(&mut app.world, path.to_str().unwrap());
    assert_eq!(op.state(), NodeLoadOpState::Loading);

    let manager = app.world.resource::<LoadedNodeRegistry>();
    assert_eq!(manager.operations().len(), 1);

    std::fs::remove_file(path).unwrap();
}

#[cfg(feature = "dimension-3d")]
#[test]
fn node_load_operation_tick_advances_state() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);

    let path = temp_node_path("async_tick_ready");
    let tree = minimal_node_file("Async Ready");
    std::fs::write(&path, crate::binary::write_binary(&tree).unwrap()).unwrap();

    let op = load_node_async(&mut app.world, path.to_str().unwrap());

    app.update();

    assert_eq!(op.state(), NodeLoadOpState::Ready);
    assert!(op.is_ready());

    std::fs::remove_file(path).unwrap();
}

#[cfg(feature = "dimension-3d")]
#[test]
fn load_with_sources_maps_each_node_to_its_entity() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);

    let tree = minimal_node_file("Pickable");
    let root_id = tree.nodes[0].id;

    let result = load_node_file_into_world_with_sources(&mut app.world, &tree).unwrap();

    // The map the editor viewport uses to resolve a picked entity back to its
    // authoring node id must cover every spawned node.
    assert_eq!(result.source_entities.len(), tree.nodes.len());
    let entity = result.source_entities[&root_id];
    assert!(result.load.all_entities.contains(&entity));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn parsed_world_load_allows_multiple_roots_and_preserves_ids() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);

    let mut tree = minimal_node_file("Two Roots");
    tree.header.format_version = crate::NODE_FILE_FORMAT;
    tree.nodes[0].dimension = Some(NodeDimension::D3.as_serialized_key().to_string().into());
    let first_root_id = tree.nodes[0].id;
    let second_root_id = Uuid::new_v4();
    tree.nodes.push(NodeData {
        id: second_root_id,
        name: "RootB".into(),
        order: 1,
        parent: None,
        dimension: Some(NodeDimension::D3.as_serialized_key().into()),
        #[cfg(feature = "dimension-3d")]
        transform_3d: Some(Default::default()),
        #[cfg(feature = "dimension-2d")]
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: crate::file::SerializedReferenceTable::new(),
        instance: None,
        overrides: None,
    });

    let result = load_node_file_into_world_with_sources(&mut app.world, &tree).unwrap();

    assert_eq!(result.load.root_entities.len(), 2);
    assert_eq!(result.source_entities.len(), 2);
    assert!(app.world.lookup_by_id(first_root_id).is_some());
    assert!(app.world.lookup_by_id(second_root_id).is_some());
}

#[cfg(feature = "dimension-3d")]
#[test]
fn save_world_node_allows_multiple_roots() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);

    let root_a = app.world.spawn();
    app.world.assign_id(root_a);
    app.world.add_component(root_a, NodeDimension::D3);
    app.world.add_component(root_a, LocalTransform3D::default());

    let root_b = app.world.spawn();
    app.world.assign_id(root_b);
    app.world.add_component(root_b, NodeDimension::D3);
    app.world.add_component(root_b, LocalTransform3D::default());

    let tree = save_world_node(
        &app.world,
        Uuid::new_v4(),
        "Two Root World",
        &[root_a, root_b],
    )
    .unwrap();

    assert_eq!(
        tree.nodes
            .iter()
            .filter(|node| node.parent.is_none())
            .count(),
        2
    );
}

#[test]
fn node_asset_refs_are_collected_from_stable_component_fields() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<CustomComponent>(
        "CustomAssetComponent",
        vec![acacia_api_desc::field_descriptor!(
            "asset",
            "Asset",
            FieldType::AssetRef { asset_type: None },
        )],
    );

    let descriptor = registry.get_by_name("CustomAssetComponent").unwrap();
    let asset = AssetId::new();
    let mut fields = acacia_binary::Table::new();
    fields.insert(
        "asset".to_string(),
        acacia_binary::Value::String(asset.to_string()),
    );
    let payload = encode_component_payload(
        &descriptor.component_descriptor,
        acacia_binary::Value::Table(fields),
    )
    .unwrap();

    let mut source = minimal_node_file("Asset Refs");
    let mut node = source.nodes.remove(0);
    node.components
        .insert(component_storage_key(descriptor.descriptor.id), payload);
    let node_file = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Asset Refs".to_string(),
            format_version: crate::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![node],
    };

    let refs = collect_node_asset_refs(&registry, &node_file).unwrap();
    assert_eq!(refs, vec![asset]);
}

#[test]
fn node_asset_refs_can_use_component_owned_collector() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<CustomComponent>("CustomCollectorComponent", Vec::new());

    let asset = AssetId::new();
    let mut descriptor = registry
        .get_by_name("CustomCollectorComponent")
        .unwrap()
        .component_descriptor
        .clone();
    descriptor.display_name = "CustomCollectorComponent".to_string();

    let serialize_fn: crate::registry::SerializeFn = Arc::new(|_world, _entity| {
        Ok(Some(acacia_binary::Value::Table(
            acacia_binary::Table::new(),
        )))
    });
    let deserialize_fn: crate::registry::DeserializeFn = Arc::new(|_world, _entity, _value| Ok(()));
    let collected_asset = asset;
    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        "CustomCollectorComponent",
        descriptor,
        ComponentTypeId::of::<CustomComponent>(),
        deserialize_fn,
        Vec::new(),
    )
    .with_authoring(serialize_fn, None)
    .with_asset_dependency_collector(Arc::new(move |_| Ok(vec![collected_asset])));
    registry.register_custom(descriptor);

    let descriptor = registry.get_by_name("CustomCollectorComponent").unwrap();
    let payload = encode_component_payload(
        &descriptor.component_descriptor,
        acacia_binary::Value::Table(Default::default()),
    )
    .unwrap();

    let mut source = minimal_node_file("Custom Asset Refs");
    let mut node = source.nodes.remove(0);
    node.components
        .insert(component_storage_key(descriptor.descriptor.id), payload);
    let node_file = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "Custom Asset Refs".to_string(),
            format_version: crate::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![node],
    };

    let refs = collect_node_asset_refs(&registry, &node_file).unwrap();
    assert_eq!(refs, vec![asset]);
}

#[test]
fn load_node_async_missing_node_file_fails_operation() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);

    let path = temp_node_path("missing");
    let op = load_node_async(&mut app.world, path.to_str().unwrap());

    assert_eq!(op.state(), NodeLoadOpState::Failed);
}

#[cfg(all(feature = "console", feature = "dimension-3d"))]
#[test]
fn node_load_console_command_loads_node_immediately() {
    let path = temp_node_path("console_load");
    let tree = minimal_node_file("Console Load");
    std::fs::write(&path, crate::binary::write_binary(&tree).unwrap()).unwrap();

    let mut registry = CommandRegistry::new();
    register_node_console_commands(&mut registry);

    let mut world = World::new();
    let result =
        registry.execute_with_world(&format!("node.load {}", path.display()), Some(&mut world));

    match result {
        CommandResult::Ok(Some(text)) => {
            assert!(text.contains("Loaded node 'Console Load'"));
            assert_eq!(world.alive_count(), 1);
            assert_eq!(
                world.resource::<LoadedNodeRegistry>().loaded_nodes().len(),
                1
            );
        }
        other => panic!("expected successful node.load, got {other:?}"),
    }

    std::fs::remove_file(path).unwrap();
}
