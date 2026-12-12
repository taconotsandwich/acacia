use super::*;
use crate::registry::NodeComponentRegistry;
#[cfg(any(feature = "managed-scripting", feature = "dimension-3d"))]
use crate::save::{save_node, to_toml_string};
use acacia_api_desc::FieldType;
#[cfg(any(feature = "managed-scripting", feature = "dimension-3d"))]
use acacia_api_desc::{ComponentCategory, ComponentClassification, ComponentDimension};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::tags::{Tags, Name};
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::World;
#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
struct Health {
    hp: u32,
    max_hp: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
struct Speed {
    value: f32,
}

#[cfg(feature = "managed-scripting")]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
struct GenericReferenceOwner {
    #[serde(rename = "Root")]
    root: i64,
}

#[cfg(feature = "managed-scripting")]
fn canonical_field_blob(
    entry: acacia_script_fields::field_map::FieldBlobEntry,
) -> acacia_script_fields::field_map::FieldBlobEntry {
    acacia_script_fields::field_map::seal_script_layout_fingerprint(entry).unwrap()
}

fn setup_world() -> World {
    let mut world = World::new();
    #[cfg(feature = "dimension-3d")]
    world.register_clonable_component::<LocalTransform3D>("LocalTransform3D");
    #[cfg(feature = "dimension-3d")]
    world.register_clonable_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_clonable_component::<NodeDimension>("NodeDimension");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_clonable_component::<Health>("Health");
    world.register_clonable_component::<Speed>("Speed");
    world
}

fn setup_registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Health>(
        "Health",
        vec![
            acacia_api_desc::field_descriptor!("hp", "HP", FieldType::U32),
            acacia_api_desc::field_descriptor!("max_hp", "Max HP", FieldType::U32),
        ],
    );
    registry.register_with_fields::<Speed>(
        "Speed",
        vec![acacia_api_desc::field_descriptor!("value", "Value", FieldType::F32)],
    );
    registry
}

#[cfg(feature = "managed-scripting")]
fn setup_reference_component_registry() -> NodeComponentRegistry {
    let mut registry = setup_registry();
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("script://GameAssembly/Game.ReferenceHolder").unwrap(),
        "GenericReferenceOwner",
        "Generic Reference Owner",
        ComponentCategory::Custom("script".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let contract = acacia_api_desc::ReferenceContract {
        declared_type: "Game.SurvivingReference".to_string(),
        implementers: vec![acacia_api_desc::ReferenceImplementer {
            full_name: "Game.SurvivingReference".to_string(),
            type_id: SURVIVING_REFERENCE_TYPE,
        }],
    };
    descriptor.fields = vec![
        acacia_api_desc::field_descriptor!(
            "Root",
            "Root",
            FieldType::Reference {
                contract: contract.clone(),
            },
        ),
        acacia_api_desc::field_descriptor!(
            "Targets",
            "Targets",
            FieldType::Array {
                element: Box::new(FieldType::Reference {
                    contract: contract.clone(),
                }),
            },
        ),
        acacia_api_desc::field_descriptor!(
            "AggregateSet",
            "Aggregate Set",
            FieldType::Array {
                element: Box::new(FieldType::Table {
                    fields: vec![
                        acacia_api_desc::field_descriptor!("Target", "Target", FieldType::Reference { contract }),
                        acacia_api_desc::field_descriptor!("Marker", "Marker", FieldType::I32),
                    ],
                }),
            },
        ),
    ];
    registry.register_with_component_descriptor::<GenericReferenceOwner>(
        "GenericReferenceOwner",
        descriptor,
    );
    registry
}

#[cfg(feature = "managed-scripting")]
fn setup_incomplete_reference_component_registry() -> NodeComponentRegistry {
    let mut registry = setup_registry();
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("script://GameAssembly/Game.ReferenceHolder").unwrap(),
        "GenericReferenceOwner",
        "Generic Reference Owner",
        ComponentCategory::Custom("script".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields = vec![acacia_api_desc::field_descriptor!(
        "Root",
        "Root",
        FieldType::Reference {
            contract: acacia_api_desc::ReferenceContract {
                declared_type: "Game.SurvivingReference".to_string(),
                implementers: vec![acacia_api_desc::ReferenceImplementer {
                    full_name: "Game.SurvivingReference".to_string(),
                    type_id: SURVIVING_REFERENCE_TYPE,
                }],
            },
        },
    )];
    registry.register_with_component_descriptor::<GenericReferenceOwner>(
        "GenericReferenceOwner",
        descriptor,
    );
    registry
}

#[test]
fn loaded_name_clones_mutates_and_drops_independently() {
    let source_name = "named-entity-with-independent-owned-storage";
    let source = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Name Clone"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "{source_name}"
order = 0
dimension = "general"
"#
    );
    let mut world = setup_world();
    let loaded = load_node(&mut world, &setup_registry(), &source).expect("load named entity");
    let original = loaded.root_entities[0];
    let cloned = world
        .clone_entity_recursive(original, None)
        .expect("clone named entity");

    let original_storage = world
        .get_component::<Name>(original)
        .expect("original name")
        .as_str()
        .as_ptr();
    let cloned_storage = world
        .get_component::<Name>(cloned)
        .expect("cloned name")
        .as_str()
        .as_ptr();
    assert_ne!(original_storage, cloned_storage);
    world
        .get_component_mut::<Name>(cloned)
        .expect("mutable cloned name")
        .0
        .push_str("-changed");
    assert_eq!(
        world
            .get_component::<Name>(original)
            .expect("original name after clone mutation")
            .as_str(),
        source_name
    );
    assert_eq!(
        world
            .get_component::<Name>(cloned)
            .expect("cloned name after mutation")
            .as_str(),
        format!("{source_name}-changed")
    );
    assert!(world.despawn(original));
    assert!(world.despawn(cloned));
}

struct NodeCloneSafetyFixture {
    root: acacia_core::Entity,
    remapped_child_source: uuid::Uuid,
    external_child_source: uuid::Uuid,
    external_root: acacia_core::Entity,
}

fn spawn_node_clone_safety_fixture(world: &mut World, suffix: &str) -> NodeCloneSafetyFixture {
    let root = world.spawn();
    let remapped_child = world.spawn();
    let external_child = world.spawn();
    let external_root = world.spawn();
    world.set_parent(remapped_child, root);
    world.set_parent(external_child, root);

    if world.get_resource::<acacia_ecs::TagRegistry>().is_none() {
        world.insert_resource(acacia_ecs::TagRegistry::new([
            "root-game-tag-source-first", "root-game-tag-source-first-clone", "root-game-tag-clone-first",
        ]).unwrap());
    }
    world.set_tags(root, [format!("root-game-tag-{suffix}")]).unwrap();
    world.add_component(
        root,
        NodeInstance {
            source_path: format!("res://instances/root-{suffix}.acacia"),
        },
    );
    let mut dynamic = acacia_ecs::DynamicComponents::default();
    let mut table = acacia_binary::Table::new();
    table.insert(
        "label".to_owned(),
        acacia_binary::Value::String(format!("dynamic-label-{suffix}")),
    );
    dynamic.set("Runtime.Dynamic".to_owned(), table);
    world.add_component(root, dynamic);

    let root_source = uuid::Uuid::new_v4();
    let remapped_child_source = uuid::Uuid::new_v4();
    let external_child_source = uuid::Uuid::new_v4();
    world.add_component(
        root,
        NodeInstanceSource {
            asset_id: Some(AssetId::from_uuid(Uuid::from_u128(73))),
            source_path: format!("res://sources/root-{suffix}.acacia"),
            source_node: root_source,
            instance_root: root,
        },
    );
    world.add_component(
        remapped_child,
        NodeInstanceSource {
            asset_id: Some(AssetId::from_uuid(Uuid::from_u128(73))),
            source_path: format!("res://sources/child-{suffix}.acacia"),
            source_node: remapped_child_source,
            instance_root: root,
        },
    );
    world.add_component(
        external_child,
        NodeInstanceSource {
            asset_id: Some(AssetId::from_uuid(Uuid::from_u128(73))),
            source_path: format!("res://sources/external-{suffix}.acacia"),
            source_node: external_child_source,
            instance_root: external_root,
        },
    );
    NodeCloneSafetyFixture {
        root,
        remapped_child_source,
        external_child_source,
        external_root,
    }
}

fn cloned_instance_member(
    world: &World,
    cloned_root: acacia_core::Entity,
    source_node: uuid::Uuid,
) -> acacia_core::Entity {
    world
        .get_component::<Children>(cloned_root)
        .unwrap()
        .0
        .iter()
        .copied()
        .find(|entity| {
            world
                .get_component::<NodeInstanceSource>(*entity)
                .is_some_and(|source| source.source_node == source_node)
        })
        .expect("cloned instance member")
}

#[test]
fn node_heap_components_clone_independently_and_remap_instance_roots_per_subtree() {
    let mut world = World::new();
    crate::plugin::ensure_node_runtime(&mut world);
    crate::plugin::ensure_node_runtime(&mut world);
    for id in [
        acacia_core::ComponentTypeId::of::<Name>(),
        acacia_core::ComponentTypeId::of::<Tags>(),
        acacia_core::ComponentTypeId::of::<acacia_ecs::DynamicComponents>(),
        acacia_core::ComponentTypeId::of::<NodeInstance>(),
        acacia_core::ComponentTypeId::of::<NodeInstanceSource>(),
    ] {
        assert_eq!(
            world.component_registry().get(id).unwrap().clone_behavior,
            acacia_core::CloneBehavior::Copy
        );
    }

    let fixture = spawn_node_clone_safety_fixture(&mut world, "source-first");
    let first_clone = world
        .clone_entity_recursive(fixture.root, None)
        .expect("first subtree clone");
    let first_remapped_child =
        cloned_instance_member(&world, first_clone, fixture.remapped_child_source);
    let first_external_child =
        cloned_instance_member(&world, first_clone, fixture.external_child_source);
    assert_eq!(
        world
            .get_component::<NodeInstanceSource>(first_clone)
            .unwrap()
            .instance_root,
        first_clone
    );
    assert_eq!(
        world
            .get_component::<NodeInstanceSource>(first_remapped_child)
            .unwrap()
            .instance_root,
        first_clone
    );
    assert_eq!(
        world
            .get_component::<NodeInstanceSource>(first_external_child)
            .unwrap()
            .instance_root,
        fixture.external_root
    );

    assert_eq!(world.get_component::<Tags>(fixture.root).as_deref(), world.get_component::<Tags>(first_clone).as_deref());
    assert_ne!(
        world
            .get_component::<NodeInstance>(fixture.root)
            .unwrap()
            .source_path
            .as_ptr(),
        world
            .get_component::<NodeInstance>(first_clone)
            .unwrap()
            .source_path
            .as_ptr()
    );
    assert_ne!(
        world
            .get_component::<NodeInstanceSource>(fixture.root)
            .unwrap()
            .source_path
            .as_ptr(),
        world
            .get_component::<NodeInstanceSource>(first_clone)
            .unwrap()
            .source_path
            .as_ptr()
    );
    world.set_tags(first_clone, ["root-game-tag-source-first-clone"]).unwrap();
    world
        .get_component_mut::<NodeInstance>(first_clone)
        .unwrap()
        .source_path
        .push_str("-clone");
    world
        .get_component_mut::<NodeInstanceSource>(first_clone)
        .unwrap()
        .source_path
        .push_str("-clone");
    world
        .get_component_mut::<acacia_ecs::DynamicComponents>(first_clone)
        .unwrap()
        .get_mut("Runtime.Dynamic")
        .unwrap()
        .insert("clone_only".to_owned(), acacia_binary::Value::Boolean(true));
    assert_eq!(
        tag_name(&world, fixture.root),
        "root-game-tag-source-first"
    );
    assert_eq!(
        world
            .get_component::<NodeInstance>(fixture.root)
            .unwrap()
            .source_path,
        "res://instances/root-source-first.acacia"
    );
    assert_eq!(
        world
            .get_component::<NodeInstanceSource>(fixture.root)
            .unwrap()
            .source_path,
        "res://sources/root-source-first.acacia"
    );
    assert!(world
        .get_component::<acacia_ecs::DynamicComponents>(fixture.root)
        .unwrap()
        .get("Runtime.Dynamic")
        .unwrap()
        .get("clone_only")
        .is_none());

    let second_clone = world
        .clone_entity_recursive(fixture.root, None)
        .expect("second subtree clone");
    let second_remapped_child =
        cloned_instance_member(&world, second_clone, fixture.remapped_child_source);
    assert_ne!(second_clone, first_clone);
    assert_eq!(
        world
            .get_component::<NodeInstanceSource>(second_clone)
            .unwrap()
            .instance_root,
        second_clone
    );
    assert_eq!(
        world
            .get_component::<NodeInstanceSource>(second_remapped_child)
            .unwrap()
            .instance_root,
        second_clone
    );
    assert_eq!(world.current_recursive_clone_target(fixture.root), None);

    world.despawn_recursive(fixture.root);
    assert!(!world.is_alive(fixture.root));
    assert_eq!(
        tag_name(&world, first_clone),
        "root-game-tag-source-first-clone"
    );
    world.despawn_recursive(first_clone);
    world.despawn_recursive(second_clone);
    assert!(world.despawn(fixture.external_root));

    let reverse = spawn_node_clone_safety_fixture(&mut world, "clone-first");
    let reverse_clone = world
        .clone_entity_recursive(reverse.root, None)
        .expect("reverse-order subtree clone");
    world.despawn_recursive(reverse_clone);
    assert_eq!(
        tag_name(&world, reverse.root),
        "root-game-tag-clone-first"
    );
    world.despawn_recursive(reverse.root);
    assert!(world.despawn(reverse.external_root));
}

fn tag_name(world: &World, entity: acacia_core::Entity) -> String {
    let tags = world.get_component::<Tags>(entity).unwrap();
    let tag = tags.iter().next().unwrap();
    world.resource::<acacia_ecs::TagRegistry>().name(tag).unwrap().to_owned()
}
