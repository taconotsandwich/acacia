use super::*;
use crate::registry::NodeComponentRegistry;
use crate::save::{save_node, to_toml_string};
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    FieldDescriptor, FieldType,
};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::tags::{GameTag, Name};
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::World;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Health {
    hp: u32,
    max_hp: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Speed {
    value: f32,
}

#[cfg(feature = "scripting")]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct GenericReferenceOwner {
    #[serde(rename = "Root")]
    root: i64,
}

#[cfg(feature = "scripting")]
fn canonical_field_blob(
    entry: acacia_scripting_core::field_map::FieldBlobEntry,
) -> acacia_scripting_core::field_map::FieldBlobEntry {
    acacia_scripting_core::field_map::seal_script_layout_fingerprint(entry).unwrap()
}

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<NodeDimension>("NodeDimension");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<Health>("Health");
    world.register_component::<Speed>("Speed");
    world
}

fn setup_registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Health>(
        "Health",
        vec![
            FieldDescriptor::new("hp", "HP", FieldType::U32),
            FieldDescriptor::new("max_hp", "Max HP", FieldType::U32),
        ],
    );
    registry.register_with_fields::<Speed>(
        "Speed",
        vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
    );
    registry
}

#[cfg(feature = "scripting")]
fn setup_reference_component_registry() -> NodeComponentRegistry {
    let mut registry = setup_registry();
    let mut descriptor = ComponentDescriptor::new(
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
        FieldDescriptor::new(
            "Root",
            "Root",
            FieldType::Reference {
                contract: contract.clone(),
            },
        ),
        FieldDescriptor::new(
            "Targets",
            "Targets",
            FieldType::Array {
                element: Box::new(FieldType::Reference {
                    contract: contract.clone(),
                }),
            },
        ),
        FieldDescriptor::new(
            "AggregateSet",
            "Aggregate Set",
            FieldType::Array {
                element: Box::new(FieldType::Table {
                    fields: vec![
                        FieldDescriptor::new("Target", "Target", FieldType::Reference { contract }),
                        FieldDescriptor::new("Marker", "Marker", FieldType::I32),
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

#[cfg(feature = "scripting")]
fn setup_incomplete_reference_component_registry() -> NodeComponentRegistry {
    let mut registry = setup_registry();
    let mut descriptor = ComponentDescriptor::new(
        DescriptorKey::new("script://GameAssembly/Game.ReferenceHolder").unwrap(),
        "GenericReferenceOwner",
        "Generic Reference Owner",
        ComponentCategory::Custom("script".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields = vec![FieldDescriptor::new(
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
        .clone_entity_recursive(original, None, None)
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

    world.add_component(root, GameTag::new(format!("root-game-tag-{suffix}")));
    world.add_component(
        root,
        NodeInstance {
            source_path: format!("res://instances/root-{suffix}.acacia"),
        },
    );
    let mut dynamic = acacia_ecs::DynamicComponents::default();
    let mut table = toml::Table::new();
    table.insert(
        "label".to_owned(),
        toml::Value::String(format!("dynamic-label-{suffix}")),
    );
    dynamic.set("Runtime.Dynamic".to_owned(), table);
    world.add_component(root, dynamic);

    let root_source = uuid::Uuid::new_v4();
    let remapped_child_source = uuid::Uuid::new_v4();
    let external_child_source = uuid::Uuid::new_v4();
    world.add_component(
        root,
        NodeInstanceSource {
            source_path: format!("res://sources/root-{suffix}.acacia"),
            source_node: root_source,
            instance_root: root,
        },
    );
    world.add_component(
        remapped_child,
        NodeInstanceSource {
            source_path: format!("res://sources/child-{suffix}.acacia"),
            source_node: remapped_child_source,
            instance_root: root,
        },
    );
    world.add_component(
        external_child,
        NodeInstanceSource {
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
        acacia_core::ComponentTypeId::of::<GameTag>(),
        acacia_core::ComponentTypeId::of::<acacia_ecs::DynamicComponents>(),
        acacia_core::ComponentTypeId::of::<NodeInstance>(),
        acacia_core::ComponentTypeId::of::<NodeInstanceSource>(),
    ] {
        assert!(world
            .component_registry()
            .get(id)
            .unwrap()
            .clone_fn
            .is_some());
    }

    let fixture = spawn_node_clone_safety_fixture(&mut world, "source-first");
    let first_clone = world
        .clone_entity_recursive(fixture.root, None, None)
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

    assert_ne!(
        world
            .get_component::<GameTag>(fixture.root)
            .unwrap()
            .as_str()
            .as_ptr(),
        world
            .get_component::<GameTag>(first_clone)
            .unwrap()
            .as_str()
            .as_ptr()
    );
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
    world
        .get_component_mut::<GameTag>(first_clone)
        .unwrap()
        .0
        .push_str("-clone");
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
        .insert("clone_only".to_owned(), toml::Value::Boolean(true));
    assert_eq!(
        world
            .get_component::<GameTag>(fixture.root)
            .unwrap()
            .as_str(),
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
        .clone_entity_recursive(fixture.root, None, None)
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
        world
            .get_component::<GameTag>(first_clone)
            .unwrap()
            .as_str(),
        "root-game-tag-source-first-clone"
    );
    world.despawn_recursive(first_clone);
    world.despawn_recursive(second_clone);
    assert!(world.despawn(fixture.external_root));

    let reverse = spawn_node_clone_safety_fixture(&mut world, "clone-first");
    let reverse_clone = world
        .clone_entity_recursive(reverse.root, None, None)
        .expect("reverse-order subtree clone");
    world.despawn_recursive(reverse_clone);
    assert_eq!(
        world
            .get_component::<GameTag>(reverse.root)
            .unwrap()
            .as_str(),
        "root-game-tag-clone-first"
    );
    world.despawn_recursive(reverse.root);
    assert!(world.despawn(reverse.external_root));
}

#[cfg(not(feature = "scripting"))]
#[test]
fn scripting_off_rejects_reference_tables_instead_of_dropping_them() {
    let mut world = setup_world();
    let error = load_node(
        &mut world,
        &setup_registry(),
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "References"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "general"

[node.refs.1]
type_id = "1"
fixed = []
"#,
    )
    .unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
}

#[cfg(feature = "scripting")]
fn renamed_script_field_map() -> acacia_scripting_core::field_map::FieldMapResource {
    use acacia_scripting_core::field_map::{FieldBlobEntry, FieldMapResource};

    const CURRENT_NAME: &str = "Game.Current";
    const LEGACY_NAME: &str = "Game.Legacy";
    let current_id = xxhash_rust::xxh64::xxh64(CURRENT_NAME.as_bytes(), 0);
    let legacy_id = xxhash_rust::xxh64::xxh64(LEGACY_NAME.as_bytes(), 0);
    let mut field_map =
        FieldMapResource::from_entries(vec![canonical_field_blob(FieldBlobEntry {
            network_schema_id: 0,
            type_id: current_id,
            layout_fingerprint: 0,
            type_aliases: vec![legacy_id],
            blob_size: 0,
            blob_alignment: 1,
            fields: vec![],
            dynamic_fields: vec![],
            default_blob: vec![],
            dynamic_defaults: vec![],
        })]);
    field_map.register_name(CURRENT_NAME.to_owned(), current_id);
    field_map
}

#[cfg(feature = "scripting")]
const SERIALIZED_REFERENCE_ROOT_SCRIPT: &str = "Game.ReferenceRoot";
#[cfg(feature = "scripting")]
const SERIALIZED_REFERENCE_ROOT_SCRIPT_TYPE: u64 = 0xa102;

#[cfg(feature = "scripting")]
fn serialized_reference_field_map() -> acacia_scripting_core::field_map::FieldMapResource {
    use acacia_scripting_core::field_map::{
        seal_field_map_metadata_layout_fingerprints, FieldBlobEntry, FieldEntry, FieldMapMetadata,
        FieldMapResource, ReferenceBinding, ReferenceContract, ReferenceContractId,
        ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry, SerializedTypeOwnerKind,
        FIELD_TAG_REFERENCE_RID,
    };

    const TYPE_ID: u64 = 0xa100;
    let mut field_map = FieldMapResource::from_metadata(
        seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![FieldBlobEntry {
                network_schema_id: 0,
                type_id: SERIALIZED_REFERENCE_ROOT_SCRIPT_TYPE,
                layout_fingerprint: 0,
                type_aliases: Vec::new(),
                blob_size: 8,
                blob_alignment: 8,
                fields: vec![FieldEntry {
                    replication: Default::default(),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "Root".to_string(),
                    aliases: Vec::new(),
                }],
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 8],
                dynamic_defaults: Vec::new(),
            }],
            reference_types: vec![ReferenceTypeEntry {
                full_name: "Game.Link".to_string(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    network_schema_id: 0,
                    type_id: TYPE_ID,
                    layout_fingerprint: 0,
                    type_aliases: vec![0xa101],
                    blob_size: 8,
                    blob_alignment: 8,
                    fields: vec![FieldEntry {
                        replication: Default::default(),
                        type_tag: FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 0,
                        name: "Next".to_string(),
                        aliases: Vec::new(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 8],
                    dynamic_defaults: Vec::new(),
                },
            }],
            reference_contracts: vec![ReferenceContract {
                declared_type: "Game.Link".to_string(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.Link".to_string(),
                    type_id: TYPE_ID,
                }],
            }],
            reference_bindings: vec![
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Reference,
                    owner_type_id: TYPE_ID,
                    field_name: "Next".to_string(),
                    role: ReferenceFieldRole::Fixed,
                    contract_id: ReferenceContractId(0),
                },
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Script,
                    owner_type_id: SERIALIZED_REFERENCE_ROOT_SCRIPT_TYPE,
                    field_name: "Root".to_string(),
                    role: ReferenceFieldRole::Fixed,
                    contract_id: ReferenceContractId(0),
                },
            ],
        })
        .unwrap(),
    );
    field_map.register_name(
        SERIALIZED_REFERENCE_ROOT_SCRIPT.to_string(),
        SERIALIZED_REFERENCE_ROOT_SCRIPT_TYPE,
    );
    field_map
}

#[cfg(feature = "scripting")]
fn reference_node_toml(refs: &str) -> String {
    format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "References"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "general"

[node.scripts."Game.ReferenceRoot"]
Root = 1

{refs}
"#
    )
}

#[cfg(feature = "scripting")]
const SURVIVING_REFERENCE_TYPE: u64 = 0xa200;
#[cfg(feature = "scripting")]
const SURVIVING_REFERENCE_ALIAS: u64 = 0xa201;
#[cfg(feature = "scripting")]
const OTHER_REFERENCE_TYPE: u64 = 0xa300;
#[cfg(feature = "scripting")]
const MISSING_REFERENCE_TYPE: u64 = 0xbeef;
#[cfg(feature = "scripting")]
const SECOND_MISSING_REFERENCE_TYPE: u64 = 0xbef0;
#[cfg(feature = "scripting")]
const REFERENCE_SCRIPT_TYPE: u64 = 0x3b05_464c_d96e_ae90;
#[cfg(feature = "scripting")]
const REFERENCE_SCRIPT_NAME: &str = "Game.ReferenceHolder";

#[cfg(feature = "scripting")]
fn missing_type_reference_field_map() -> acacia_scripting_core::field_map::FieldMapResource {
    use acacia_scripting_core::field_map::{
        seal_field_map_metadata_layout_fingerprints, AggregateLeaf, DynamicFieldDefault,
        DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FieldBlobEntry, FieldEntry,
        FieldMapMetadata, FieldMapResource, ReferenceBinding, ReferenceContract,
        ReferenceContractId, ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry,
        SerializedTypeOwnerKind, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_I32, FIELD_TAG_REFERENCE_RID,
    };

    let aggregate_layout = vec![
        AggregateLeaf {
            path: "Target".to_string(),
            tag: FIELD_TAG_REFERENCE_RID,
            aliases: Vec::new(),
        },
        AggregateLeaf {
            path: "Marker".to_string(),
            tag: DYNAMIC_TAG_I32,
            aliases: Vec::new(),
        },
    ];
    let array = DynamicFieldEntry {
        replication: Default::default(),
        kind: DynamicFieldKind::Array,
        element_tag: FIELD_TAG_REFERENCE_RID,
        key_tag: 0,
        value_tag: 0,
        name: "Array".to_string(),
        aliases: vec!["LegacyArray".to_string(), "OlderArray".to_string()],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let list = DynamicFieldEntry {
        replication: Default::default(),
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "List".to_string(),
        aliases: Vec::new(),
        element_layout: aggregate_layout.clone(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let lookup = DynamicFieldEntry {
        replication: Default::default(),
        kind: DynamicFieldKind::Dictionary,
        element_tag: 0,
        key_tag: DYNAMIC_TAG_I32,
        value_tag: FIELD_TAG_REFERENCE_RID,
        name: "Lookup".to_string(),
        aliases: Vec::new(),
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let set = DynamicFieldEntry {
        replication: Default::default(),
        kind: DynamicFieldKind::Set,
        element_tag: DYNAMIC_TAG_AGGREGATE,
        key_tag: 0,
        value_tag: 0,
        name: "Set".to_string(),
        aliases: Vec::new(),
        element_layout: aggregate_layout.clone(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let targets = DynamicFieldEntry {
        replication: Default::default(),
        name: "Targets".to_string(),
        ..array.clone()
    };
    let aggregate_set = DynamicFieldEntry {
        replication: Default::default(),
        name: "AggregateSet".to_string(),
        ..set.clone()
    };
    let empty = 0i32.to_le_bytes().to_vec();
    let dynamic_defaults = |fields: &[DynamicFieldEntry]| {
        fields
            .iter()
            .map(|field| DynamicFieldDefault {
                name: field.name.clone(),
                bytes: empty.clone(),
            })
            .collect::<Vec<_>>()
    };
    let reference_dynamic = vec![array, list, lookup, set];
    let script_dynamic = vec![aggregate_set, targets];
    let metadata = FieldMapMetadata {
        script_types: vec![FieldBlobEntry {
            network_schema_id: 0,
            type_id: REFERENCE_SCRIPT_TYPE,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size: 8,
            blob_alignment: 8,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Root".to_string(),
                aliases: Vec::new(),
            }],
            dynamic_fields: script_dynamic.clone(),
            default_blob: vec![0; 8],
            dynamic_defaults: dynamic_defaults(&script_dynamic),
        }],
        reference_types: vec![
            ReferenceTypeEntry {
                full_name: "Game.SurvivingReference".to_string(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    network_schema_id: 0,
                    type_id: SURVIVING_REFERENCE_TYPE,
                    layout_fingerprint: 0,
                    type_aliases: vec![SURVIVING_REFERENCE_ALIAS],
                    blob_size: 8,
                    blob_alignment: 8,
                    fields: vec![FieldEntry {
                        replication: Default::default(),
                        type_tag: FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 0,
                        name: "Next".to_string(),
                        aliases: Vec::new(),
                    }],
                    dynamic_fields: reference_dynamic.clone(),
                    default_blob: vec![0; 8],
                    dynamic_defaults: dynamic_defaults(&reference_dynamic),
                },
            },
            ReferenceTypeEntry {
                full_name: "Game.OtherReference".to_string(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    network_schema_id: 0,
                    type_id: OTHER_REFERENCE_TYPE,
                    layout_fingerprint: 0,
                    type_aliases: Vec::new(),
                    blob_size: 8,
                    blob_alignment: 8,
                    fields: vec![FieldEntry {
                        replication: Default::default(),
                        type_tag: FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 0,
                        name: "Next".to_string(),
                        aliases: Vec::new(),
                    }],
                    dynamic_fields: Vec::new(),
                    default_blob: vec![0; 8],
                    dynamic_defaults: Vec::new(),
                },
            },
        ],
        reference_contracts: vec![
            ReferenceContract {
                declared_type: "Game.SurvivingReference".to_string(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.SurvivingReference".to_string(),
                    type_id: SURVIVING_REFERENCE_TYPE,
                }],
            },
            ReferenceContract {
                declared_type: "Game.OtherReference".to_string(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.OtherReference".to_string(),
                    type_id: OTHER_REFERENCE_TYPE,
                }],
            },
        ],
        reference_bindings: vec![
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: SURVIVING_REFERENCE_TYPE,
                field_name: "Next".to_string(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: SURVIVING_REFERENCE_TYPE,
                field_name: "Array".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: SURVIVING_REFERENCE_TYPE,
                field_name: "List".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: Some("Target".to_string()),
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: SURVIVING_REFERENCE_TYPE,
                field_name: "Lookup".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Value,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: SURVIVING_REFERENCE_TYPE,
                field_name: "Set".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: Some("Target".to_string()),
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: REFERENCE_SCRIPT_TYPE,
                field_name: "Root".to_string(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: REFERENCE_SCRIPT_TYPE,
                field_name: "AggregateSet".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: Some("Target".to_string()),
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: REFERENCE_SCRIPT_TYPE,
                field_name: "Targets".to_string(),
                role: ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Element,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: OTHER_REFERENCE_TYPE,
                field_name: "Next".to_string(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(1),
            },
        ],
    };
    let mut field_map = FieldMapResource::from_metadata(
        seal_field_map_metadata_layout_fingerprints(metadata).unwrap(),
    );
    field_map.register_name(REFERENCE_SCRIPT_NAME.to_string(), REFERENCE_SCRIPT_TYPE);
    field_map
}

#[cfg(feature = "scripting")]
fn rid_collection(targets: &[u64]) -> Vec<u8> {
    let mut bytes = i32::try_from(targets.len()).unwrap().to_le_bytes().to_vec();
    for target in targets {
        bytes.extend_from_slice(&target.to_le_bytes());
    }
    bytes
}

#[cfg(feature = "scripting")]
fn aggregate_collection(targets: &[u64], marker: i32) -> Vec<u8> {
    let mut bytes = i32::try_from(targets.len()).unwrap().to_le_bytes().to_vec();
    for target in targets {
        bytes.extend_from_slice(&12i32.to_le_bytes());
        bytes.extend_from_slice(&target.to_le_bytes());
        bytes.extend_from_slice(&marker.to_le_bytes());
    }
    bytes
}

#[cfg(feature = "scripting")]
fn rid_dictionary(entries: &[(i32, u64)]) -> Vec<u8> {
    let mut bytes = i32::try_from(entries.len()).unwrap().to_le_bytes().to_vec();
    for (key, target) in entries {
        bytes.extend_from_slice(&key.to_le_bytes());
        bytes.extend_from_slice(&target.to_le_bytes());
    }
    bytes
}

#[cfg(feature = "scripting")]
fn surviving_reference_entry(
    type_id: u64,
    next: u64,
    array: &[u64],
    list: &[u64],
    lookup: &[(i32, u64)],
    set: &[u64],
) -> crate::file::SerializedReferenceEntry {
    let mut dynamic = std::collections::BTreeMap::new();
    dynamic.insert("Array".to_string(), rid_collection(array));
    dynamic.insert("List".to_string(), aggregate_collection(list, 7));
    dynamic.insert("Lookup".to_string(), rid_dictionary(lookup));
    dynamic.insert("Set".to_string(), aggregate_collection(set, 7));
    crate::file::SerializedReferenceEntry::new(type_id, next.to_le_bytes().to_vec(), dynamic)
        .unwrap()
}

#[cfg(feature = "scripting")]
fn reference_script_table() -> toml::Table {
    let aggregate = |target| {
        let mut value = toml::Table::new();
        value.insert("Target".to_string(), toml::Value::Integer(target));
        value.insert("Marker".to_string(), toml::Value::Integer(7));
        toml::Value::Table(value)
    };
    let mut table = toml::Table::new();
    table.insert("Root".to_string(), toml::Value::Integer(2));
    table.insert(
        "Targets".to_string(),
        toml::Value::Array(vec![toml::Value::Integer(2), toml::Value::Integer(4)]),
    );
    table.insert(
        "AggregateSet".to_string(),
        toml::Value::Array(vec![aggregate(2), aggregate(3)]),
    );
    table
}

#[cfg(feature = "scripting")]
fn missing_type_node_file() -> crate::file::NodeFile {
    let mut refs = crate::file::SerializedReferenceTable::new();
    refs.insert(
        1,
        surviving_reference_entry(
            SURVIVING_REFERENCE_ALIAS,
            2,
            &[2, 4],
            &[4],
            &[(9, 3)],
            &[2, 3],
        ),
    )
    .unwrap();
    refs.insert(
        2,
        crate::file::SerializedReferenceEntry::new(
            MISSING_REFERENCE_TYPE,
            vec![0xff],
            std::collections::BTreeMap::new(),
        )
        .unwrap(),
    )
    .unwrap();
    refs.insert(
        3,
        crate::file::SerializedReferenceEntry::new(
            SECOND_MISSING_REFERENCE_TYPE,
            Vec::new(),
            std::collections::BTreeMap::new(),
        )
        .unwrap(),
    )
    .unwrap();
    refs.insert(
        4,
        surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 1, &[], &[], &[], &[]),
    )
    .unwrap();
    let mut scripts = toml::Table::new();
    scripts.insert(
        REFERENCE_SCRIPT_NAME.to_string(),
        toml::Value::Table(reference_script_table()),
    );
    crate::file::NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(1),
            name: "Missing reference types".to_string(),
            format_version: 1,
            settings: crate::file::NodeSettings::default(),
        },
        nodes: vec![crate::file::NodeData {
            id: Uuid::from_u128(0x10),
            name: "Root".to_string(),
            order: 0,
            parent: None,
            dimension: Some("general".to_string()),
            transform_3d: None,
            transform_2d: None,
            components: toml::Table::new(),
            scripts,
            refs,
            instance: None,
            overrides: None,
        }],
    }
}

#[cfg(feature = "scripting")]
#[test]
fn load_materializes_forward_reference_cycles_in_one_transaction_and_save_preserves_them() {
    const TYPE_ID: u64 = 0xa100;
    let mut world = setup_world();
    world.insert_resource(serialized_reference_field_map());
    let source = reference_node_toml(
        r#"
[node.refs.1]
type_id = "41216"
fixed = [2, 0, 0, 0, 0, 0, 0, 0]

[node.refs.2]
type_id = "41216"
fixed = [1, 0, 0, 0, 0, 0, 0, 0]
"#,
    );
    let loaded = load_node(&mut world, &setup_registry(), &source).unwrap();
    let entity = loaded.all_entities[0];
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .expect("reference table must materialize directly on the entity");
    assert_eq!(table.len(), 2);
    assert_eq!(table.entity(), Some(entity));
    assert_eq!(
        table
            .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
            .unwrap()
            .concrete_type_id(),
        TYPE_ID
    );

    let saved = save_node(
        &world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Saved References",
        &[entity],
    )
    .unwrap();
    assert_eq!(saved.nodes[0].refs.len(), 2);
    assert_eq!(
        saved.nodes[0].refs,
        parse_node_file(&source).unwrap().nodes[0].refs
    );
}

#[cfg(feature = "scripting")]
#[test]
fn reusable_node_instantiation_materializes_a_fresh_bound_reference_table() {
    let mut world = setup_world();
    world.insert_resource(serialized_reference_field_map());
    let source = reference_node_toml(
        r#"
[node.refs.1]
type_id = "41216"
fixed = [1, 0, 0, 0, 0, 0, 0, 0]
"#,
    );
    let node_file = parse_node_file(&source).unwrap();
    let loaded = instantiate_node_file(&mut world, &setup_registry(), &node_file, None).unwrap();
    let entity = loaded.all_entities[0];
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap();
    assert_eq!(table.entity(), Some(entity));
    assert_eq!(table.len(), 1);
}

#[cfg(feature = "scripting")]
#[test]
fn historical_reference_alias_loads_from_text_and_packed_data_and_saves_canonically() {
    const CANONICAL_TYPE_ID: u64 = 0xa100;
    let source = reference_node_toml(
        r#"
[node.refs.1]
type_id = "41217"
fixed = [0, 0, 0, 0, 0, 0, 0, 0]
"#,
    );

    let mut text_world = setup_world();
    text_world.insert_resource(serialized_reference_field_map());
    let text = load_node(&mut text_world, &setup_registry(), &source).unwrap();
    let text_entity = text.all_entities[0];
    let text_table = text_world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(text_entity)
        .unwrap();
    assert_eq!(
        text_table
            .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
            .unwrap()
            .concrete_type_id(),
        CANONICAL_TYPE_ID
    );
    let saved = save_node(
        &text_world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Canonical alias",
        &[text_entity],
    )
    .unwrap();
    assert_eq!(
        saved.nodes[0].refs.get(1).unwrap().type_id(),
        CANONICAL_TYPE_ID
    );

    let parsed = parse_node_file(&source).unwrap();
    let packed = crate::binary::write_binary(&parsed).unwrap();
    let unpacked = crate::binary::read_binary(&packed).unwrap();
    let mut packed_world = setup_world();
    packed_world.insert_resource(serialized_reference_field_map());
    let packed = load_node_file(&mut packed_world, &setup_registry(), &unpacked).unwrap();
    let packed_table = packed_world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(packed.all_entities[0])
        .unwrap();
    assert_eq!(
        packed_table
            .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
            .unwrap()
            .concrete_type_id(),
        CANONICAL_TYPE_ID
    );
}

#[cfg(feature = "scripting")]
fn replace_reference_entry_dynamic_key(
    file: &mut crate::file::NodeFile,
    rid: u64,
    canonical: &str,
    aliases: &[&str],
) {
    let mut rebuilt = crate::file::SerializedReferenceTable::new();
    for (entry_rid, entry) in file.nodes[0].refs.entries() {
        let replacement = if entry_rid == rid {
            let mut dynamic = entry.dynamic().clone();
            let bytes = dynamic.remove(canonical).unwrap();
            for alias in aliases {
                dynamic.insert((*alias).to_string(), bytes.clone());
            }
            crate::file::SerializedReferenceEntry::new(
                entry.type_id(),
                entry.fixed().to_vec(),
                dynamic,
            )
            .unwrap()
        } else {
            entry.clone()
        };
        rebuilt.insert(entry_rid, replacement).unwrap();
    }
    file.nodes[0].refs = rebuilt;
}

#[cfg(feature = "scripting")]
#[test]
fn reference_dynamic_alias_loads_from_text_and_packed_and_save_emits_only_canonical_key() {
    let mut source = missing_type_node_file();
    replace_reference_entry_dynamic_key(&mut source, 1, "Array", &["LegacyArray"]);

    let text = to_toml_string(&source).unwrap();
    let mut text_world = setup_world();
    text_world.insert_resource(missing_type_reference_field_map());
    let loaded = load_node(&mut text_world, &setup_registry(), &text).unwrap();
    let entity = loaded.all_entities[0];
    let table = text_world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap();
    let entry = table
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .unwrap();
    assert!(entry.dynamic().contains_key("Array"));
    assert!(!entry.dynamic().contains_key("LegacyArray"));
    let saved = save_node(
        &text_world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Canonical dynamic alias",
        &[entity],
    )
    .unwrap();
    let saved_entry = saved.nodes[0].refs.get(1).unwrap();
    assert!(saved_entry.dynamic().contains_key("Array"));
    assert!(!saved_entry.dynamic().contains_key("LegacyArray"));

    let packed = crate::binary::write_binary(&source).unwrap();
    let packed = crate::binary::read_binary(&packed).unwrap();
    let mut packed_world = setup_world();
    packed_world.insert_resource(missing_type_reference_field_map());
    let packed_loaded = load_node_file(&mut packed_world, &setup_registry(), &packed).unwrap();
    let packed_entry = packed_world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(packed_loaded.all_entities[0])
        .unwrap()
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .unwrap();
    assert!(packed_entry.dynamic().contains_key("Array"));
    assert!(!packed_entry.dynamic().contains_key("LegacyArray"));
}

#[cfg(feature = "scripting")]
#[test]
fn reference_dynamic_alias_duplicates_fail_before_spawning() {
    for aliases in [
        &["Array", "LegacyArray"][..],
        &["LegacyArray", "OlderArray"][..],
    ] {
        let mut source = missing_type_node_file();
        replace_reference_entry_dynamic_key(&mut source, 1, "Array", aliases);
        let mut world = setup_world();
        world.insert_resource(missing_type_reference_field_map());
        let error = load_node_file(&mut world, &setup_registry(), &source).unwrap_err();
        assert!(matches!(error, NodeError::ReferenceTable { .. }));
        assert!(error.to_string().contains("appears through both"));
        assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
    }
}

#[cfg(feature = "scripting")]
#[test]
fn load_then_save_collects_preexisting_orphan_cycle_and_keeps_shared_reachable_cycle() {
    let mut source = missing_type_node_file();
    source.nodes[0]
        .refs
        .insert(
            8,
            surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 9, &[], &[], &[], &[]),
        )
        .unwrap();
    source.nodes[0]
        .refs
        .insert(
            9,
            surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 8, &[], &[], &[], &[]),
        )
        .unwrap();

    let mut world = setup_world();
    world.insert_resource(missing_type_reference_field_map());
    let loaded = load_node_file(&mut world, &setup_registry(), &source).unwrap();
    let entity = loaded.all_entities[0];
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap();
    assert_eq!(table.len(), 2);
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .is_some());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(4).unwrap())
        .is_some());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(8).unwrap())
        .is_none());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(9).unwrap())
        .is_none());

    let saved = save_node(
        &world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Swept",
        &[entity],
    )
    .unwrap();
    assert_eq!(saved.nodes[0].refs.len(), 2);
    assert!(saved.nodes[0].refs.get(1).is_some());
    assert!(saved.nodes[0].refs.get(4).is_some());
    assert!(saved.nodes[0].refs.get(8).is_none());
    assert!(saved.nodes[0].refs.get(9).is_none());
}

#[cfg(feature = "scripting")]
fn install_generic_reference_component(
    file: &mut crate::file::NodeFile,
    registry: &NodeComponentRegistry,
    root: i64,
) {
    file.nodes[0].scripts.clear();
    let descriptor = registry.get_by_name("GenericReferenceOwner").unwrap();
    let fields = toml::Table::from_iter([("Root".to_string(), toml::Value::Integer(root))]);
    let payload = crate::file::encode_component_payload(
        &descriptor.component_descriptor,
        toml::Value::Table(fields),
    )
    .unwrap();
    file.nodes[0].components.insert(
        crate::file::component_storage_key(descriptor.descriptor.id),
        payload,
    );
}

#[cfg(feature = "scripting")]
#[test]
fn generic_component_owner_roots_and_missing_type_repair_use_the_authoritative_layout() {
    let registry = setup_reference_component_registry();
    let mut source = missing_type_node_file();
    install_generic_reference_component(&mut source, &registry, 4);
    let mut world = setup_world();
    world.register_component::<GenericReferenceOwner>("GenericReferenceOwner");
    world.insert_resource(missing_type_reference_field_map());
    let loaded = load_node_file(&mut world, &registry, &source).unwrap();
    let entity = loaded.all_entities[0];
    assert_eq!(
        world
            .get_component::<GenericReferenceOwner>(entity)
            .unwrap()
            .root,
        4
    );
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap();
    assert_eq!(table.len(), 2);
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .is_some());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(4).unwrap())
        .is_some());
    let saved = save_node(
        &world,
        &registry,
        Uuid::from_u128(0x99),
        "Generic owner",
        &[entity],
    )
    .unwrap();
    assert_eq!(saved.nodes[0].refs.len(), 2);

    let mut missing = missing_type_node_file();
    install_generic_reference_component(&mut missing, &registry, 2);
    let mut repaired_world = setup_world();
    repaired_world.register_component::<GenericReferenceOwner>("GenericReferenceOwner");
    repaired_world.insert_resource(missing_type_reference_field_map());
    let repaired = load_node_file(&mut repaired_world, &registry, &missing).unwrap();
    let repaired_entity = repaired.all_entities[0];
    assert_eq!(
        repaired_world
            .get_component::<GenericReferenceOwner>(repaired_entity)
            .unwrap()
            .root,
        0
    );
    assert!(repaired_world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(repaired_entity)
        .is_none());
}

#[cfg(feature = "scripting")]
#[test]
fn generic_component_api_and_field_map_layout_mismatch_fails_before_spawning() {
    let registry = setup_incomplete_reference_component_registry();
    let mut source = missing_type_node_file();
    install_generic_reference_component(&mut source, &registry, 4);
    let mut world = setup_world();
    world.register_component::<GenericReferenceOwner>("GenericReferenceOwner");
    world.insert_resource(missing_type_reference_field_map());
    let error = load_node_file(&mut world, &registry, &source).unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(error.to_string().contains("no matching API reference leaf"));
    assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
}

#[cfg(feature = "scripting")]
fn add_orphan_self_cycle(table: &mut acacia_scripting_core::ScriptReferenceTable) -> u64 {
    let initial = surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 0, &[], &[], &[], &[]);
    let id = table
        .insert(
            initial.type_id(),
            acacia_scripting_core::ReferencePayload::new(
                initial.fixed().to_vec(),
                initial.dynamic().clone(),
            ),
        )
        .unwrap();
    let cycle = surviving_reference_entry(SURVIVING_REFERENCE_TYPE, id.get(), &[], &[], &[], &[]);
    table
        .replace_payload(
            id,
            acacia_scripting_core::ReferencePayload::new(
                cycle.fixed().to_vec(),
                cycle.dynamic().clone(),
            ),
        )
        .unwrap();
    id.get()
}

#[cfg(feature = "scripting")]
fn install_live_existing_native_reference_owner(world: &mut World, entity: acacia_core::Entity) {
    use acacia_scripting_core::{
        CallbackMask, FfiEntity, GCHandle, ManagedScriptEntry, ManagedScriptStore, ScriptSlot,
        ScriptTypeId, ScriptTypeMap,
    };

    let root = 4u64.to_le_bytes();
    let mut script_types = ScriptTypeMap::new();
    let script_type_id = ScriptTypeId(REFERENCE_SCRIPT_TYPE);
    let layout_fingerprint = world
        .get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
        .and_then(|field_map| field_map.get_by_id(script_type_id.0))
        .map(|entry| entry.layout_fingerprint)
        .expect("reference script metadata must be installed before registration");
    script_types.register(
        script_type_id,
        REFERENCE_SCRIPT_NAME.to_string(),
        layout_fingerprint,
        CallbackMask::ALL,
    );
    script_types.register_field_blob(script_type_id, 8, 8, 8);
    world.insert_resource(script_types);

    let slot = ScriptSlot::new(GCHandle(1), FfiEntity::from(entity).0, CallbackMask::ALL);
    let mut store = ManagedScriptStore::new();
    store
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, root.to_vec()),
            root.len(),
        )
        .unwrap();
    world.insert_resource(store);
}

#[cfg(feature = "scripting")]
#[test]
fn save_roots_from_authored_materialized_and_existing_native_script_owners() {
    for origin in ["authored", "materialized", "existing-native"] {
        let mut world = setup_world();
        world.insert_resource(missing_type_reference_field_map());
        let loaded =
            load_node_file(&mut world, &setup_registry(), &missing_type_node_file()).unwrap();
        let entity = loaded.all_entities[0];
        let orphan = add_orphan_self_cycle(
            world
                .get_component_mut::<acacia_scripting_core::ScriptReferenceTable>(entity)
                .unwrap(),
        );
        match origin {
            "authored" => {}
            "materialized" => world
                .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
                .unwrap()
                .insert_materialized(
                    REFERENCE_SCRIPT_NAME.to_string(),
                    4u64.to_le_bytes().to_vec(),
                ),
            "existing-native" => {
                world
                    .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
                    .unwrap()
                    .insert_existing_native(REFERENCE_SCRIPT_NAME.to_string());
                install_live_existing_native_reference_owner(&mut world, entity);
            }
            _ => unreachable!(),
        }

        let saved = save_node(
            &world,
            &setup_registry(),
            Uuid::from_u128(0x99),
            origin,
            &[entity],
        )
        .unwrap();
        assert_eq!(saved.nodes[0].refs.len(), 2, "{origin}");
        assert!(saved.nodes[0].refs.get(1).is_some(), "{origin}");
        assert!(saved.nodes[0].refs.get(4).is_some(), "{origin}");
        assert!(saved.nodes[0].refs.get(orphan).is_none(), "{origin}");
    }
}

#[cfg(feature = "scripting")]
#[test]
fn unknown_reference_owners_fail_load_and_save_transactionally() {
    let mut unknown_script = missing_type_node_file();
    unknown_script.nodes[0].scripts.insert(
        "Game.UnknownOwner".to_string(),
        toml::Value::Table(toml::Table::new()),
    );
    let mut script_world = setup_world();
    script_world.insert_resource(missing_type_reference_field_map());
    let error = load_node_file(&mut script_world, &setup_registry(), &unknown_script).unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(error.to_string().contains("reachability is unknown"));
    assert!(script_world.lookup_by_id(Uuid::from_u128(0x10)).is_none());

    let mut unknown_component = missing_type_node_file();
    unknown_component.nodes[0].components.insert(
        "00000000-0000-0000-0000-00000000ffff".to_string(),
        toml::Value::Table(toml::Table::new()),
    );
    let mut component_world = setup_world();
    component_world.insert_resource(missing_type_reference_field_map());
    let error =
        load_node_file(&mut component_world, &setup_registry(), &unknown_component).unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(error.to_string().contains("reachability is unknown"));
    assert!(component_world
        .lookup_by_id(Uuid::from_u128(0x10))
        .is_none());

    let mut save_world = setup_world();
    save_world.insert_resource(missing_type_reference_field_map());
    let loaded = load_node_file(
        &mut save_world,
        &setup_registry(),
        &missing_type_node_file(),
    )
    .unwrap();
    let entity = loaded.all_entities[0];
    save_world
        .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
        .unwrap()
        .insert_authored("Game.UnknownOwner".to_string(), b"Value = 7\n".to_vec());
    let before_len = save_world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .unwrap()
        .len();
    let error = save_node(
        &save_world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Unknown owner",
        &[entity],
    )
    .unwrap_err();
    assert!(matches!(error, NodeError::ReferenceTable { .. }));
    assert!(error.to_string().contains("reachability is unknown"));
    assert_eq!(
        save_world
            .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
            .unwrap()
            .len(),
        before_len
    );
    assert!(save_world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .unwrap()
        .scripts
        .contains_key("Game.UnknownOwner"));
}

#[cfg(feature = "scripting")]
#[test]
fn nonempty_reference_save_rejects_hidden_pending_owner_failures() {
    for case in [
        "materialized-size",
        "existing-native-without-live",
        "missing-layout",
        "invalid-toml",
    ] {
        let mut world = setup_world();
        world.insert_resource(missing_type_reference_field_map());
        let loaded =
            load_node_file(&mut world, &setup_registry(), &missing_type_node_file()).unwrap();
        let entity = loaded.all_entities[0];
        let pending = world
            .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
            .unwrap();
        match case {
            "materialized-size" => {
                pending.insert_materialized(REFERENCE_SCRIPT_NAME.to_string(), vec![1, 2, 3])
            }
            "existing-native-without-live" => {
                pending.insert_existing_native(REFERENCE_SCRIPT_NAME.to_string())
            }
            "missing-layout" => {
                pending.insert_materialized("Game.UnknownOwner".to_string(), Vec::new())
            }
            "invalid-toml" => pending.insert_authored(
                REFERENCE_SCRIPT_NAME.to_string(),
                b"Root = [not valid".to_vec(),
            ),
            _ => unreachable!(),
        }
        let before_len = world
            .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
            .unwrap()
            .len();
        let error = save_node(
            &world,
            &setup_registry(),
            Uuid::from_u128(0x99),
            case,
            &[entity],
        )
        .unwrap_err();
        assert!(matches!(error, NodeError::ReferenceTable { .. }), "{case}");
        assert_eq!(
            world
                .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
                .unwrap()
                .len(),
            before_len,
            "{case}"
        );
    }
}

#[cfg(feature = "scripting")]
#[test]
fn instance_reference_override_is_repaired_and_swept_after_expansion() {
    let source = missing_type_node_file();
    let mut override_refs = source.nodes[0].refs.clone();
    override_refs
        .insert(
            8,
            surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 9, &[], &[], &[], &[]),
        )
        .unwrap();
    override_refs
        .insert(
            9,
            surviving_reference_entry(SURVIVING_REFERENCE_TYPE, 8, &[], &[], &[], &[]),
        )
        .unwrap();
    let mut overrides = toml::Table::new();
    overrides.insert(
        "refs".to_string(),
        toml::Value::try_from(override_refs).unwrap(),
    );
    let world_file = crate::file::NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(0x700),
            name: "Instance references".to_string(),
            format_version: 1,
            settings: crate::file::NodeSettings::default(),
        },
        nodes: vec![crate::file::NodeData {
            id: Uuid::from_u128(0x701),
            name: "Instance".to_string(),
            order: 0,
            parent: None,
            dimension: Some("general".to_string()),
            transform_3d: None,
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            refs: crate::file::SerializedReferenceTable::new(),
            instance: Some("node_asset://reference-source".to_string()),
            overrides: Some(overrides),
        }],
    };
    let world_toml = to_toml_string(&world_file).unwrap();
    let mut world = setup_world();
    world.insert_resource(missing_type_reference_field_map());
    let loaded = load_node_with_resolver(
        &mut world,
        &setup_registry(),
        &world_toml,
        &mut StaticResolver(source),
    )
    .unwrap();
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(loaded.all_entities[0])
        .unwrap();
    assert_eq!(table.len(), 2);
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .is_some());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(4).unwrap())
        .is_some());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(8).unwrap())
        .is_none());
    assert!(table
        .get(acacia_scripting_core::ReferenceId::new(9).unwrap())
        .is_none());
}

#[cfg(feature = "scripting")]
#[test]
fn load_rejects_missing_targets_and_layout_mismatches_before_spawning() {
    let invalid_documents = [
        reference_node_toml(
            r#"
[node.refs.1]
type_id = "41216"
fixed = [99, 0, 0, 0, 0, 0, 0, 0]
"#,
        ),
        reference_node_toml(
            r#"
[node.refs.1]
type_id = "41216"
fixed = []
"#,
        ),
    ];

    for source in invalid_documents {
        let mut world = setup_world();
        world.insert_resource(serialized_reference_field_map());
        let error = load_node(&mut world, &setup_registry(), &source).unwrap_err();
        assert!(matches!(error, NodeError::ReferenceTable { .. }));
        assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
    }
}

#[cfg(feature = "scripting")]
#[test]
fn missing_types_null_every_owner_shape_warn_deterministically_and_save_survivors() {
    let source_file = missing_type_node_file();

    let mut preview_world = setup_world();
    preview_world.insert_resource(missing_type_reference_field_map());
    let mut preview = source_file.clone();
    let prepared =
        prepare_reference_tables(&preview_world, &setup_registry(), &mut preview.nodes).unwrap();
    assert_eq!(
        prepared.warnings,
        vec![
            "Node 00000000-0000-0000-0000-000000000010 dropped serialized reference RID 2 because concrete type ID 0x000000000000beef is absent from the authoritative reference schema".to_string(),
            "Node 00000000-0000-0000-0000-000000000010 dropped serialized reference RID 3 because concrete type ID 0x000000000000bef0 is absent from the authoritative reference schema".to_string(),
        ]
    );
    assert_eq!(prepared.tables.len(), 1);

    let source = to_toml_string(&source_file).unwrap();
    let mut world = setup_world();
    world.insert_resource(missing_type_reference_field_map());
    let loaded = load_node(&mut world, &setup_registry(), &source).unwrap();
    let entity = loaded.all_entities[0];
    let table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .expect("surviving references must attach");
    assert_eq!(table.len(), 2);
    let first = table
        .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
        .unwrap();
    assert_eq!(first.concrete_type_id(), SURVIVING_REFERENCE_TYPE);
    assert_eq!(first.fixed(), &0u64.to_le_bytes());
    assert_eq!(first.dynamic()["Array"], rid_collection(&[0, 4]));
    assert_eq!(first.dynamic()["List"], aggregate_collection(&[4], 7));
    assert_eq!(first.dynamic()["Lookup"], rid_dictionary(&[(9, 0)]));
    assert_eq!(first.dynamic()["Set"], aggregate_collection(&[0], 7));
    assert_eq!(
        table
            .get(acacia_scripting_core::ReferenceId::new(4).unwrap())
            .unwrap()
            .fixed(),
        &1u64.to_le_bytes()
    );

    let pending = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .expect("authored script fields must remain staged");
    let authored: toml::Table =
        toml::from_str(std::str::from_utf8(&pending.scripts[REFERENCE_SCRIPT_NAME]).unwrap())
            .unwrap();
    assert_eq!(authored["Root"].as_integer(), Some(0));
    assert_eq!(
        authored["Targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_integer().unwrap())
            .collect::<Vec<_>>(),
        vec![0, 4]
    );
    let aggregate_set = authored["AggregateSet"].as_array().unwrap();
    assert_eq!(aggregate_set.len(), 1);
    assert_eq!(
        aggregate_set[0].as_table().unwrap()["Target"].as_integer(),
        Some(0)
    );

    let saved = save_node(
        &world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "Canonical surviving references",
        &[entity],
    )
    .unwrap();
    let saved_node = &saved.nodes[0];
    assert_eq!(saved_node.refs.len(), 2);
    assert!(saved_node.refs.get(2).is_none());
    assert!(saved_node.refs.get(3).is_none());
    assert_eq!(
        saved_node.refs.get(1).unwrap().type_id(),
        SURVIVING_REFERENCE_TYPE
    );
    assert_eq!(saved_node.refs.get(1).unwrap().fixed(), &0u64.to_le_bytes());
    assert_eq!(
        saved_node.refs.get(1).unwrap().dynamic()["Set"],
        aggregate_collection(&[0], 7)
    );
    let saved_script = saved_node.scripts[REFERENCE_SCRIPT_NAME]
        .as_table()
        .unwrap();
    assert_eq!(saved_script["Root"].as_integer(), Some(0));
    assert_eq!(saved_script["AggregateSet"].as_array().unwrap().len(), 1);

    let packed = crate::binary::write_binary(&source_file).unwrap();
    let unpacked = crate::binary::read_binary(&packed).unwrap();
    let mut packed_world = setup_world();
    packed_world.insert_resource(missing_type_reference_field_map());
    let packed_loaded = load_node_file(&mut packed_world, &setup_registry(), &unpacked).unwrap();
    let packed_table = packed_world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(packed_loaded.all_entities[0])
        .unwrap();
    assert_eq!(packed_table.len(), 2);
    assert_eq!(
        packed_table
            .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
            .unwrap()
            .concrete_type_id(),
        SURVIVING_REFERENCE_TYPE
    );
}

#[cfg(feature = "scripting")]
#[test]
fn reusable_instantiation_drops_missing_types_into_fresh_canonical_tables() {
    let source = missing_type_node_file();
    let mut world = setup_world();
    world.insert_resource(missing_type_reference_field_map());

    let first = instantiate_node_file(&mut world, &setup_registry(), &source, None).unwrap();
    let first_entity = first.all_entities[0];
    let first_table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(first_entity)
        .unwrap();
    let first_owner = first_table.owner();
    assert_eq!(first_table.entity(), Some(first_entity));
    assert_eq!(first_table.len(), 2);
    assert_eq!(
        first_table
            .get(acacia_scripting_core::ReferenceId::new(1).unwrap())
            .unwrap()
            .concrete_type_id(),
        SURVIVING_REFERENCE_TYPE
    );

    let second = instantiate_node_file(&mut world, &setup_registry(), &source, None).unwrap();
    let second_entity = second.all_entities[0];
    let second_table = world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(second_entity)
        .unwrap();
    assert_eq!(second_table.entity(), Some(second_entity));
    assert_eq!(second_table.len(), 2);
    assert_ne!(second_table.owner(), first_owner);
    assert_ne!(first_entity, second_entity);
}

#[cfg(feature = "scripting")]
#[test]
fn all_missing_reference_entries_leave_no_empty_table_and_null_script_roots() {
    let mut source = missing_type_node_file();
    let mut refs = crate::file::SerializedReferenceTable::new();
    refs.insert(
        2,
        crate::file::SerializedReferenceEntry::new(
            MISSING_REFERENCE_TYPE,
            vec![0xff],
            std::collections::BTreeMap::new(),
        )
        .unwrap(),
    )
    .unwrap();
    source.nodes[0].refs = refs;
    let mut script = toml::Table::new();
    script.insert("Root".to_string(), toml::Value::Integer(2));
    source.nodes[0].scripts.insert(
        REFERENCE_SCRIPT_NAME.to_string(),
        toml::Value::Table(script),
    );

    let mut world = setup_world();
    world.insert_resource(missing_type_reference_field_map());
    let loaded = load_node_file(&mut world, &setup_registry(), &source).unwrap();
    let entity = loaded.all_entities[0];
    assert!(world
        .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
        .is_none());
    let pending = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .unwrap();
    let authored: toml::Table =
        toml::from_str(std::str::from_utf8(&pending.scripts[REFERENCE_SCRIPT_NAME]).unwrap())
            .unwrap();
    assert_eq!(authored["Root"].as_integer(), Some(0));

    let saved = save_node(
        &world,
        &setup_registry(),
        Uuid::from_u128(0x99),
        "All missing",
        &[entity],
    )
    .unwrap();
    assert!(saved.nodes[0].refs.is_empty());
}

#[cfg(feature = "scripting")]
#[test]
fn missing_type_repair_keeps_other_reference_failures_transactional() {
    let empty_entry = |type_id, next| surviving_reference_entry(type_id, next, &[], &[], &[], &[]);
    let file_with = |refs: crate::file::SerializedReferenceTable, scripts: toml::Table| {
        let mut file = missing_type_node_file();
        file.nodes[0].refs = refs;
        file.nodes[0].scripts = scripts;
        file
    };
    let no_scripts = toml::Table::new();
    let mut invalid_files = Vec::new();

    let mut missing_target = crate::file::SerializedReferenceTable::new();
    missing_target
        .insert(1, empty_entry(SURVIVING_REFERENCE_TYPE, 99))
        .unwrap();
    invalid_files.push(file_with(missing_target, no_scripts.clone()));

    let valid = empty_entry(SURVIVING_REFERENCE_TYPE, 0);
    let mut fixed_layout = crate::file::SerializedReferenceTable::new();
    fixed_layout
        .insert(
            1,
            crate::file::SerializedReferenceEntry::new(
                SURVIVING_REFERENCE_TYPE,
                Vec::new(),
                valid.dynamic().clone(),
            )
            .unwrap(),
        )
        .unwrap();
    invalid_files.push(file_with(fixed_layout, no_scripts.clone()));

    let mut malformed_dynamic = valid.dynamic().clone();
    malformed_dynamic.insert("Array".to_string(), vec![1, 0, 0]);
    let mut malformed = crate::file::SerializedReferenceTable::new();
    malformed
        .insert(
            1,
            crate::file::SerializedReferenceEntry::new(
                SURVIVING_REFERENCE_TYPE,
                0u64.to_le_bytes().to_vec(),
                malformed_dynamic,
            )
            .unwrap(),
        )
        .unwrap();
    invalid_files.push(file_with(malformed, no_scripts.clone()));

    let mut mismatch = crate::file::SerializedReferenceTable::new();
    mismatch
        .insert(1, empty_entry(SURVIVING_REFERENCE_TYPE, 2))
        .unwrap();
    mismatch
        .insert(
            2,
            crate::file::SerializedReferenceEntry::new(
                OTHER_REFERENCE_TYPE,
                0u64.to_le_bytes().to_vec(),
                std::collections::BTreeMap::new(),
            )
            .unwrap(),
        )
        .unwrap();
    invalid_files.push(file_with(mismatch, no_scripts.clone()));

    let mut valid_refs = crate::file::SerializedReferenceTable::new();
    valid_refs
        .insert(1, empty_entry(SURVIVING_REFERENCE_TYPE, 0))
        .unwrap();
    let mut invalid_script = toml::Table::new();
    let mut invalid_script_fields = toml::Table::new();
    invalid_script_fields.insert("Root".to_string(), toml::Value::Integer(99));
    invalid_script.insert(
        REFERENCE_SCRIPT_NAME.to_string(),
        toml::Value::Table(invalid_script_fields),
    );
    invalid_files.push(file_with(valid_refs, invalid_script));

    for invalid in invalid_files {
        let mut world = setup_world();
        world.insert_resource(missing_type_reference_field_map());
        let error = load_node_file(&mut world, &setup_registry(), &invalid).unwrap_err();
        assert!(matches!(error, NodeError::ReferenceTable { .. }));
        assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
    }
}

#[cfg(feature = "scripting")]
#[test]
fn load_never_drops_reference_tables_when_the_field_map_is_missing() {
    let source = reference_node_toml(
        r#"
[node.refs.1]
type_id = "41216"
fixed = [0, 0, 0, 0, 0, 0, 0, 0]
"#,
    );
    let mut world = setup_world();
    let error = load_node(&mut world, &setup_registry(), &source).unwrap_err();
    assert!(matches!(error, NodeError::ReferenceFieldMapRequired { .. }));
    assert!(world.lookup_by_id(Uuid::from_u128(0x10)).is_none());
}

#[cfg(feature = "scripting")]
#[test]
fn load_canonicalizes_historical_script_type_name_before_staging_pending_fields() {
    const CURRENT_NAME: &str = "Game.Current";
    const LEGACY_NAME: &str = "Game.Legacy";
    let mut world = setup_world();
    world.insert_resource(renamed_script_field_map());

    let result = load_node(
        &mut world,
        &setup_registry(),
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Renamed Script"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "general"

[node.scripts."Game.Legacy"]
Value = 7
"#,
    )
    .unwrap();

    let pending = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(result.all_entities[0])
        .expect("renamed script must be staged");
    assert!(pending.scripts.contains_key(CURRENT_NAME));
    assert!(!pending.scripts.contains_key(LEGACY_NAME));
    assert_eq!(
        std::str::from_utf8(&pending.scripts[CURRENT_NAME]).unwrap(),
        "Value = 7\n"
    );
}

#[cfg(feature = "scripting")]
#[test]
fn load_rejects_canonical_and_historical_names_for_the_same_script() {
    let mut world = setup_world();
    world.insert_resource(renamed_script_field_map());

    let error = load_node(
        &mut world,
        &setup_registry(),
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Renamed Script Collision"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "general"

[node.scripts."Game.Current"]
Value = 1

[node.scripts."Game.Legacy"]
Value = 2
"#,
    )
    .unwrap_err();

    assert!(matches!(error, NodeError::ScriptFieldAlias { .. }));
    assert!(error.to_string().contains("canonical and historical names"));
    assert!(
        world.lookup_by_id(Uuid::from_u128(0x10)).is_none(),
        "name collision must fail before spawning the authored node"
    );
}

struct StaticResolver(NodeFile);
impl crate::node_instance::NodeInstanceResolver for StaticResolver {
    fn resolve(&mut self, _source_path: &str) -> Result<NodeFile, NodeError> {
        Ok(self.0.clone())
    }
}

fn health_component(hp: i64, max_hp: i64) -> toml::Value {
    let mut health = toml::Table::new();
    health.insert("hp".to_string(), toml::Value::Integer(hp));
    health.insert("max_hp".to_string(), toml::Value::Integer(max_hp));
    let mut comps = toml::Table::new();
    comps.insert("Health".to_string(), toml::Value::Table(health));
    toml::Value::Table(comps)
}

#[test]
fn load_node_with_resolver_expands_instance_and_applies_override() {
    let mut world = setup_world();
    NodeInstance::register(&mut world);
    NodeInstanceSource::register(&mut world);
    let registry = setup_registry();

    // NodeAsset: one root "Grunt" with Health { hp = 10, max_hp = 100 }.
    let node_asset = NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(0x500),
            name: "enemy".to_string(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x501),
            name: "Grunt".to_string(),
            order: 0,
            parent: None,
            dimension: Some("3d".to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: health_component(10, 100).as_table().cloned().unwrap(),
            scripts: toml::Table::new(),
            refs: crate::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };

    let instance_id = Uuid::from_u128(0xF00);
    let world_toml = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "world"
format_version = 1

[[node]]
id = "{instance_id}"
name = "EnemyInstance"
dimension = "3d"
instance = "node_asset://enemy"

[node.transform_3d]
position = [10.0, 0.0, -5.0]

[node.overrides.components.Health]
max_hp = 50
"#
    );

    let mut resolver = StaticResolver(node_asset);
    let result =
        load_node_with_resolver(&mut world, &registry, &world_toml, &mut resolver).unwrap();
    assert_eq!(result.all_entities.len(), 1);

    let entity = world
        .lookup_by_id(instance_id)
        .expect("instance root spawned");
    let health = world
        .get_component::<Health>(entity)
        .expect("Health merged");
    assert_eq!(health.max_hp, 50, "override applied");
    assert_eq!(health.hp, 10, "node_asset baseline preserved");

    let instance = world
        .get_component::<NodeInstance>(entity)
        .expect("NodeInstance on root");
    assert_eq!(instance.source_path, "node_asset://enemy");

    let source = world
        .get_component::<NodeInstanceSource>(entity)
        .expect("NodeInstanceSource on member");
    assert_eq!(source.source_node, Uuid::from_u128(0x501));
    assert_eq!(source.instance_root, entity);

    // Placement transform comes from the instance node, not the node_asset.
    let local = world.get_component::<LocalTransform3D>(entity).unwrap();
    assert_eq!(local.position, Vec3::new(10.0, 0.0, -5.0));
}

#[cfg(feature = "scripting")]
#[test]
fn load_node_with_resolver_rejects_scripted_instances_without_field_map() {
    let mut world = setup_world();
    let registry = setup_registry();
    let mut source_scripts = toml::Table::new();
    source_scripts.insert(
        "Game.Script".into(),
        toml::Value::Table(toml::Table::from_iter([(
            "OldValue".into(),
            toml::Value::Integer(1),
        )])),
    );
    let source = NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(0x700),
            name: "scripted".into(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x701),
            name: "Scripted".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: source_scripts,
            refs: crate::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };
    let world_toml = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000702"
name = "world"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000703"
name = "Instance"
dimension = "3d"
instance = "node_asset://scripted"

[node.transform_3d]
position = [0.0, 0.0, 0.0]

[node.overrides.scripts."Game.Script"]
NewValue = 2
"#;

    let error = load_node_with_resolver(
        &mut world,
        &registry,
        world_toml,
        &mut StaticResolver(source),
    )
    .expect_err("scripted instance expansion without alias metadata must fail");
    assert!(matches!(error, NodeError::ScriptFieldMapRequired));
    assert!(
        world.lookup_by_id(Uuid::from_u128(0x703)).is_none(),
        "failure must be atomic"
    );
}

#[cfg(feature = "scripting")]
#[test]
fn load_node_with_resolver_accepts_native_scripted_instances_without_field_map() {
    use acacia_scripting_core::PendingScriptFields;

    let mut world = setup_world();
    PendingScriptFields::register(&mut world);
    NodeInstance::register(&mut world);
    NodeInstanceSource::register(&mut world);
    let registry = setup_registry();

    // Prototype carries a native (Rust) `<crate>::<Type>` script; no field map
    // exists (C#-free project).
    let mut source_scripts = toml::Table::new();
    source_scripts.insert(
        "game::Enemy".into(),
        toml::Value::Table(toml::Table::from_iter([
            ("speed".into(), toml::Value::Integer(5)),
            ("health".into(), toml::Value::Integer(100)),
        ])),
    );
    let source = NodeFile {
        header: crate::file::NodeHeader {
            id: Uuid::from_u128(0x710),
            name: "scripted".into(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x711),
            name: "Scripted".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: source_scripts,
            refs: crate::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };

    let instance_id = Uuid::from_u128(0x713);
    let world_toml = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000712"
name = "world"
format_version = 1

[[node]]
id = "{instance_id}"
name = "Instance"
dimension = "3d"
instance = "node_asset://scripted"

[node.transform_3d]
position = [0.0, 0.0, 0.0]

[node.overrides.scripts."game::Enemy"]
speed = 9
"#
    );

    let result = load_node_with_resolver(
        &mut world,
        &registry,
        &world_toml,
        &mut StaticResolver(source),
    )
    .expect("native-only scripted instance must load without a field map");
    let entity = world
        .lookup_by_id(instance_id)
        .expect("instance root spawned");
    assert!(result.all_entities.contains(&entity));

    // The native script was staged with the instance's override merged in.
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("native script staged as PendingScriptFields");
    let blob = pending
        .scripts
        .get("game::Enemy")
        .expect("native script name preserved");
    // Native fields stage as compact TLV (never TOML text): the payload decodes
    // through the field codec, and the same bytes are not parseable as TOML.
    assert!(
        acacia_scripting_core::field_tlv::decode_fields(blob).is_ok(),
        "native fields must be a valid TLV payload, not TOML text"
    );
    let fields = acacia_scripting_core::field_tlv::decode_to_toml_table(blob)
        .expect("native fields decode from TLV");
    assert_eq!(
        fields.get("speed").and_then(toml::Value::as_integer),
        Some(9),
        "override applied: {fields:?}"
    );
    assert_eq!(
        fields.get("health").and_then(toml::Value::as_integer),
        Some(100),
        "prototype field kept: {fields:?}"
    );
}

#[test]
fn fully_qualified_descriptor_key_loads_without_short_alias_fallback() {
    let mut registry = NodeComponentRegistry::new();
    let descriptor = ComponentDescriptor::new(
        DescriptorKey::new("acacia.node.Speed").expect("valid descriptor key"),
        "Speed",
        "Speed",
        ComponentCategory::Custom("node".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    registry.register_with_component_descriptor::<Speed>("Speed", descriptor);
    let mut world = setup_world();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Descriptor Key"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."acacia.node.Speed"]
value = 2.5
"#;

    let result = load_node(&mut world, &registry, toml_str).expect("descriptor key loads");
    let entity = result.all_entities[0];
    assert_eq!(
        *world.get_component::<Speed>(entity).expect("Speed loaded"),
        Speed { value: 2.5 },
    );
}

#[test]
fn unregistered_short_component_alias_is_rejected() {
    let registry = setup_registry();
    let mut world = setup_world();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Alias Rejection"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.SpeedAlias]
value = 2.5
"#;

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::UnknownComponent(component)) if component == "SpeedAlias"
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn ten_entity_integration() {
    let mut world = setup_world();
    let registry = setup_registry();

    // Create 10 entities with 3-deep hierarchy.
    let root1 = world.spawn();
    world.assign_id(root1);
    world.add_component(
        root1,
        LocalTransform3D {
            position: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        root1,
        Health {
            hp: 100,
            max_hp: 100,
        },
    );

    let root2 = world.spawn();
    world.assign_id(root2);
    world.add_component(root2, LocalTransform3D::default());
    world.set_parent(root2, root1);

    let mut entities = vec![root1, root2];

    // 4 children of root1
    for i in 0..4 {
        let child = world.spawn();
        world.assign_id(child);
        world.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(0.0, i as f32, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(
            child,
            Speed {
                value: i as f32 * 2.0,
            },
        );
        world.set_parent(child, root1);
        entities.push(child);
    }

    // 2 children of root2
    for i in 0..2 {
        let child = world.spawn();
        world.assign_id(child);
        world.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(0.0, 0.0, i as f32),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.set_parent(child, root2);
        entities.push(child);
    }

    // 2 grandchildren of the first child of root1
    let first_child = entities[2];
    for i in 0..2 {
        let grandchild = world.spawn();
        world.assign_id(grandchild);
        world.add_component(
            grandchild,
            LocalTransform3D {
                position: Vec3::new(i as f32, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(grandchild, Health { hp: 50, max_hp: 50 });
        world.set_parent(grandchild, first_child);
        entities.push(grandchild);
    }

    assert_eq!(entities.len(), 10);

    // Save reads the authoritative dimension marker; these are all 3D nodes.
    for &entity in &entities {
        world.add_component(entity, NodeDimension::D3);
    }

    // Save
    let node_file_id = Uuid::new_v4();
    let tree = save_node(&world, &registry, node_file_id, "Integration", &entities).unwrap();
    let toml_str = to_toml_string(&tree).unwrap();

    // Load into fresh world
    let mut world2 = setup_world();
    let result = load_node(&mut world2, &registry, &toml_str).unwrap();

    assert_eq!(result.all_entities.len(), 10);
    assert_eq!(result.node_name, "Integration");

    // Verify every entity's UUID matches
    for &entity in &entities {
        let uuid = world.get_entity_id(entity).unwrap();
        let loaded_entity = world2.lookup_by_id(uuid).unwrap();
        assert!(world2.is_alive(loaded_entity));

        // Verify transforms match
        let orig_lt = world.get_component::<LocalTransform3D>(entity).unwrap();
        let loaded_lt = world2
            .get_component::<LocalTransform3D>(loaded_entity)
            .unwrap();
        assert_eq!(orig_lt.position, loaded_lt.position);
        assert_eq!(orig_lt.scale, loaded_lt.scale);
    }

    // Verify components round-tripped
    let root1_uuid = world.get_entity_id(root1).unwrap();
    let loaded_root1 = world2.lookup_by_id(root1_uuid).unwrap();
    let health = world2.get_component::<Health>(loaded_root1).unwrap();
    assert_eq!(
        *health,
        Health {
            hp: 100,
            max_hp: 100
        }
    );
}

#[test]
fn round_trip_identity() {
    let mut world1 = setup_world();
    let registry = setup_registry();

    let root = world1.spawn();
    world1.assign_id(root);
    world1.add_component(root, NodeDimension::D3);
    world1.add_component(
        root,
        LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world1.add_component(
        root,
        Health {
            hp: 42,
            max_hp: 100,
        },
    );

    let child = world1.spawn();
    world1.assign_id(child);
    world1.add_component(child, NodeDimension::D3);
    world1.add_component(
        child,
        LocalTransform3D {
            position: Vec3::new(4.0, 5.0, 6.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world1.add_component(child, Speed { value: 3.5 });
    world1.set_parent(child, root);

    let node_file_id = Uuid::new_v4();
    let tree1 = save_node(
        &world1,
        &registry,
        node_file_id,
        "RoundTrip",
        &[root, child],
    )
    .unwrap();
    let toml1 = to_toml_string(&tree1).unwrap();

    // Load into world2
    let mut world2 = setup_world();
    let result = load_node(&mut world2, &registry, &toml1).unwrap();

    // Save world2
    let tree2 = save_node(
        &world2,
        &registry,
        node_file_id,
        "RoundTrip",
        &result.all_entities,
    )
    .unwrap();
    let toml2 = to_toml_string(&tree2).unwrap();

    assert_eq!(toml1, toml2);
}

#[test]
fn missing_parent_errors_without_spawning() {
    let registry = setup_registry();
    let missing_parent = "00000000-0000-0000-0000-fffffffffff0";
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Missing Parent Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Orphan"
order = 0
dimension = "3d"
parent = "00000000-0000-0000-0000-fffffffffff0"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::MissingParent(parent)) if parent.to_string() == missing_parent
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn non_finite_transform_errors_without_spawning() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Transform Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "BadTransform"
order = 0
dimension = "3d"

[node.transform_3d]
position = [nan, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "LocalTransform3D" && message.contains("position[0]")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn zero_length_rotation_errors_without_spawning() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Rotation Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "BadRotation"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 0.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "LocalTransform3D" && message.contains("non-zero length")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn non_unit_rotation_is_normalized_on_load() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Normalize Rotation Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "ScaledRotation"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 2.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str).unwrap();
    let entity = result.all_entities[0];
    let transform = world.get_component::<LocalTransform3D>(entity).unwrap();

    assert!((transform.rotation.length() - 1.0).abs() < 1e-6);
    assert!(transform.rotation.abs_diff_eq(Quat::IDENTITY, 1e-6));
}

#[test]
fn instantiate_node_asset_rejects_invalid_root_transform_override() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Root Override Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = instantiate_node_asset(
        &mut world,
        &registry,
        toml_str,
        Some(LocalTransform3D {
            position: Vec3::new(f32::INFINITY, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }),
    );

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "LocalTransform3D" && message.contains("root_transform.position[0]")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn instantiate_node_asset_rejects_duplicate_source_uuids_without_spawning() {
    let registry = setup_registry();
    let duplicate_id = "00000000-0000-0000-0000-000000000010";
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Duplicate NodeAsset Node Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootA"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootB"
order = 1
dimension = "3d"

[node.transform_3d]
position = [1.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = instantiate_node_asset(&mut world, &registry, toml_str, None);

    assert!(matches!(
        result,
        Err(NodeError::DuplicateUuid(id)) if id.to_string() == duplicate_id
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn instantiate_node_asset_rejects_multiple_roots_without_spawning() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Multi Root NodeAsset Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootA"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000011"
name = "RootB"
order = 1
dimension = "3d"

[node.transform_3d]
position = [1.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = instantiate_node_asset(&mut world, &registry, toml_str, None);

    assert!(matches!(result, Err(NodeError::InvalidRootCount(2))));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn unknown_component_errors() {
    let registry = setup_registry();
    let unknown_id = "99999999-0000-0000-0000-000000000001";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Unknown Component Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."{unknown_id}"]

[node.components."{unknown_id}".fields]
"#
    );

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, &toml_str);

    assert!(matches!(
        result,
        Err(NodeError::UnknownComponent(component)) if component == unknown_id
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn invalid_node_name_errors_without_spawning() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Invalid Name Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "bad/name"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "Name" && message.contains("reserved character")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn malformed_descriptor_envelope_errors() {
    let registry = setup_registry();
    let descriptor_id = registry
        .get_by_name("Speed")
        .expect("Speed descriptor registered")
        .component_descriptor
        .id;
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Malformed Descriptor Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."{descriptor_id}"]
fields = 1
"#
    );

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, &toml_str);

    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, .. }) if component == descriptor_id.to_string()
    ));
    assert_eq!(world.alive_count(), 0);
}

#[test]
fn short_component_alias_is_rejected() {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Speed>(
        "SpriteRenderer2D",
        vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
    );

    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Speed>("Speed");

    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Short Alias Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TestNode"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.SpriteRenderer]
value = 3.5
"#;

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::UnknownComponent(component)) if component == "SpriteRenderer"
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "scripting")]
#[test]
fn load_attaches_pending_script_fields() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Fields Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
Target = [10.0, 0.0, 0.0]
"#;

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    let entity = result.all_entities[0];
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("entity must have PendingScriptFields");

    assert!(pending.scripts.contains_key("EnemyAI"));
    let enemy_blob = &pending.scripts["EnemyAI"];
    let enemy_toml = std::str::from_utf8(enemy_blob).unwrap();
    let parsed: toml::Table = toml::from_str(enemy_toml).unwrap();
    assert_eq!(parsed["Speed"], toml::Value::Float(5.0));
}

#[cfg(feature = "scripting")]
#[test]
fn load_stages_disabled_pending_script_fields_without_losing_attachment_state() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Disabled Script Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnabledAI]
Speed = 5.0

[node.scripts.DisabledAI]
Speed = 7.0

[node.scripts.DisabledAI.__acacia]
enabled = false
"#;

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    let entity = result.all_entities[0];
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("script tables should create PendingScriptFields");

    assert!(pending.scripts.contains_key("EnabledAI"));
    assert!(pending.scripts.contains_key("DisabledAI"));
    assert_eq!(pending.is_enabled("EnabledAI"), Some(true));
    assert_eq!(pending.is_enabled("DisabledAI"), Some(false));
    let enabled_toml = std::str::from_utf8(&pending.scripts["EnabledAI"]).unwrap();
    let parsed: toml::Table = toml::from_str(enabled_toml).unwrap();
    assert!(!parsed.contains_key(crate::file::SCRIPT_METADATA_TABLE));
    let disabled_toml = std::str::from_utf8(&pending.scripts["DisabledAI"]).unwrap();
    let parsed: toml::Table = toml::from_str(disabled_toml).unwrap();
    assert_eq!(parsed["Speed"], toml::Value::Float(7.0));
    assert!(!parsed.contains_key(crate::file::SCRIPT_METADATA_TABLE));
}

#[cfg(feature = "scripting")]
#[test]
fn load_no_scripts_no_pending_component() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "No Scripts"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Plain"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    let entity = result.all_entities[0];
    assert!(
        world.get_component::<PendingScriptFields>(entity).is_none(),
        "entity without scripts must not have PendingScriptFields"
    );
}

#[cfg(feature = "scripting")]
#[test]
fn save_preserves_pending_script_fields() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Round Trip"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
"#;

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    let result = load_node(&mut world, &registry, toml_str).unwrap();

    // Save back and verify scripts table is preserved.
    let tree = save_node(
        &world,
        &registry,
        result.node_id,
        &result.node_name,
        &result.all_entities,
    )
    .unwrap();

    assert!(
        !tree.nodes[0].scripts.is_empty(),
        "scripts table must be preserved"
    );
    assert!(tree.nodes[0].scripts.contains_key("EnemyAI"));

    let enemy = &tree.nodes[0].scripts["EnemyAI"];
    if let toml::Value::Table(t) = enemy {
        assert_eq!(t["Speed"], toml::Value::Float(5.0));
    } else {
        panic!("scripts.EnemyAI must be a table");
    }
}

/// Without the `scripting` feature there is no PendingScriptFields staging
/// component: a file carrying script tables still loads its nodes, transforms,
/// and components, the script tables are ignored, and a re-save emits an empty
/// `scripts` table.
#[cfg(not(feature = "scripting"))]
#[test]
fn scripting_off_round_trip_loads_nodes_and_drops_scripts() {
    let registry = setup_registry();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Script Round Trip"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Enemy"
order = 0
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.EnemyAI]
Speed = 5.0
"#;

    let mut world = setup_world();
    let result = load_node(&mut world, &registry, toml_str).unwrap();
    assert_eq!(result.all_entities.len(), 1);

    let entity = result.all_entities[0];
    let transform = world
        .get_component::<LocalTransform3D>(entity)
        .expect("node with script tables must still load its transform");
    assert_eq!(transform.position, Vec3::new(1.0, 2.0, 3.0));

    let tree = save_node(
        &world,
        &registry,
        result.node_id,
        &result.node_name,
        &result.all_entities,
    )
    .unwrap();
    assert!(
        tree.nodes[0].scripts.is_empty(),
        "without the scripting feature the saved scripts table must be empty"
    );
}

/// Instantiating a node asset whose script holds a node-ref pointing at a
/// sibling node in the same asset must rewrite the stored authoring UUID to
/// the sibling's freshly-spawned NodeId, so the reference resolves inside the
/// new instance instead of dangling on the unused authoring UUID.
#[cfg(feature = "scripting")]
#[test]
fn instantiate_remaps_node_ref_to_freshly_spawned_sibling() {
    use acacia_scripting_core::field_map::{
        FieldBlobEntry, FieldEntry, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    // The script type "RefHolder" has a single node-ref field "TargetNode"
    // occupying a 16-byte UUID slot (tag 18), mirroring the C# generator.
    let entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF00D_0001_u64, // arbitrary; only the name mapping is exercised here
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry {
            replication: Default::default(),
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "TargetNode".to_owned(),
            aliases: vec![],
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    });
    let type_id = entry.type_id;
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("RefHolder".to_owned(), type_id);

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.insert_resource(field_map);
    let registry = setup_registry();

    // Two sibling nodes; the parent's RefHolder script references the child by
    // its AUTHORING NodeId. Both nodes get fresh NodeIds on instantiate.
    let parent_authoring = "00000000-0000-0000-0000-0000000000a0";
    let child_authoring = "00000000-0000-0000-0000-0000000000b0";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Ref Remap Asset"
format_version = 1

[[node]]
id = "{parent_authoring}"
name = "Parent"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefHolder]
TargetNode = "{child_authoring}"

[[node]]
id = "{child_authoring}"
name = "Child"
order = 1
dimension = "3d"
parent = "{parent_authoring}"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
        .expect("instantiate must succeed");

    // The fresh NodeId the child was actually spawned with.
    let child_authoring_uuid = Uuid::parse_str(child_authoring).unwrap();
    let child_entity = result.source_entities[&child_authoring_uuid];
    let child_new_id = world
        .get_entity_id(child_entity)
        .expect("spawned child must have a NodeId");

    // Sanity: the fresh id must differ from the authoring id (it was reassigned).
    assert_ne!(child_new_id, child_authoring_uuid);

    // The parent's stored ref must now equal the child's fresh NodeId.
    let parent_authoring_uuid = Uuid::parse_str(parent_authoring).unwrap();
    let parent_entity = result.source_entities[&parent_authoring_uuid];
    let pending = world
        .get_component::<PendingScriptFields>(parent_entity)
        .expect("parent must have PendingScriptFields");
    let stored = std::str::from_utf8(&pending.scripts["RefHolder"]).unwrap();
    let parsed: toml::Table = toml::from_str(stored).unwrap();
    assert_eq!(
        parsed["TargetNode"].as_str(),
        Some(child_new_id.to_string().as_str()),
        "node ref must be remapped to the child's freshly-spawned NodeId"
    );
}

/// A node ref pointing OUTSIDE the asset (an authoring UUID not present among
/// the instantiated nodes) is left untouched — there is nothing to remap it to.
#[cfg(feature = "scripting")]
#[test]
fn instantiate_leaves_external_node_ref_untouched() {
    use acacia_scripting_core::field_map::{
        FieldBlobEntry, FieldEntry, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    let entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF00D_0002_u64,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry {
            replication: Default::default(),
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "TargetNode".to_owned(),
            aliases: vec![],
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    });
    let type_id = entry.type_id;
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("RefHolder".to_owned(), type_id);

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.insert_resource(field_map);
    let registry = setup_registry();

    let external = "00000000-0000-0000-0000-0000000000ff";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "External Ref Asset"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000a0"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefHolder]
TargetNode = "{external}"
"#
    );

    let result = instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
        .expect("instantiate must succeed");

    let root_authoring = Uuid::parse_str("00000000-0000-0000-0000-0000000000a0").unwrap();
    let root_entity = result.source_entities[&root_authoring];
    let pending = world
        .get_component::<PendingScriptFields>(root_entity)
        .expect("root must have PendingScriptFields");
    let stored = std::str::from_utf8(&pending.scripts["RefHolder"]).unwrap();
    let parsed: toml::Table = toml::from_str(stored).unwrap();
    assert_eq!(
        parsed["TargetNode"].as_str(),
        Some(external),
        "external node ref must be left untouched"
    );
}

/// Instantiating a node asset whose script holds a `List<Node>` (or `Node[]`)
/// pointing at sibling nodes must rewrite every in-asset authoring UUID stored
/// in the dynamic collection to the sibling's freshly-spawned NodeId, while
/// leaving a ref to a node outside the asset untouched. This is the dynamic-
/// collection counterpart of the fixed node-ref remap.
#[cfg(feature = "scripting")]
#[test]
fn instantiate_remaps_node_ref_collection_elements() {
    use acacia_scripting_core::field_map::{
        DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldMapResource, FIELD_TAG_NODE_REF,
    };

    // The script type "RefListHolder" has one dynamic list field "Targets"
    // whose elements are node refs (kind = List, element tag 18), mirroring the
    // C# generator's classification of `List<Node>`.
    let entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF00D_0003_u64,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::List,
            element_tag: FIELD_TAG_NODE_REF,
            key_tag: 0,
            value_tag: 0,
            name: "Targets".to_owned(),
            aliases: vec![],
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    });
    let type_id = entry.type_id;
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("RefListHolder".to_owned(), type_id);

    let mut world = setup_world();
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.insert_resource(field_map);
    let registry = setup_registry();

    // Parent references two siblings by authoring id plus one external id that
    // is not part of this asset.
    let parent_authoring = "00000000-0000-0000-0000-0000000000a0";
    let child_a_authoring = "00000000-0000-0000-0000-0000000000b0";
    let child_b_authoring = "00000000-0000-0000-0000-0000000000c0";
    let external = "00000000-0000-0000-0000-0000000000ff";
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Ref List Remap Asset"
format_version = 1

[[node]]
id = "{parent_authoring}"
name = "Parent"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts.RefListHolder]
Targets = ["{child_a_authoring}", "{external}", "{child_b_authoring}"]

[[node]]
id = "{child_a_authoring}"
name = "ChildA"
order = 1
dimension = "3d"
parent = "{parent_authoring}"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "{child_b_authoring}"
name = "ChildB"
order = 2
dimension = "3d"
parent = "{parent_authoring}"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = instantiate_node_asset_with_sources(&mut world, &registry, &toml_str, None, None)
        .expect("instantiate must succeed");

    let child_a_uuid = Uuid::parse_str(child_a_authoring).unwrap();
    let child_b_uuid = Uuid::parse_str(child_b_authoring).unwrap();
    let child_a_new = world
        .get_entity_id(result.source_entities[&child_a_uuid])
        .expect("child A must have a NodeId");
    let child_b_new = world
        .get_entity_id(result.source_entities[&child_b_uuid])
        .expect("child B must have a NodeId");
    assert_ne!(child_a_new, child_a_uuid);
    assert_ne!(child_b_new, child_b_uuid);

    let parent_uuid = Uuid::parse_str(parent_authoring).unwrap();
    let parent_entity = result.source_entities[&parent_uuid];
    let pending = world
        .get_component::<PendingScriptFields>(parent_entity)
        .expect("parent must have PendingScriptFields");
    let stored = std::str::from_utf8(&pending.scripts["RefListHolder"]).unwrap();
    let parsed: toml::Table = toml::from_str(stored).unwrap();
    let targets = parsed["Targets"]
        .as_array()
        .expect("Targets must be an array");
    let actual: Vec<&str> = targets.iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(
        actual,
        vec![
            child_a_new.to_string().as_str(),
            external,
            child_b_new.to_string().as_str(),
        ],
        "in-asset node-ref elements must be remapped to fresh NodeIds; the external ref stays"
    );
}

/// Remapping covers dotted fixed fields, direct-ref collections and dictionary
/// shapes, and aggregate element/key/value leaves while leaving external ids,
/// malformed strings, and tag-17 asset refs intact.
#[cfg(feature = "scripting")]
#[test]
fn remap_node_ref_fields_walks_direct_and_aggregate_shapes() {
    use acacia_scripting_core::field_map::{
        AggregateLeaf, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldEntry,
        FieldMapResource, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_F32, DYNAMIC_TAG_I32,
        DYNAMIC_TAG_STRING, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF,
    };

    let dynamic = |name: &str, kind, element_tag, key_tag, value_tag| DynamicFieldEntry {
        replication: Default::default(),
        kind,
        element_tag,
        key_tag,
        value_tag,
        name: name.to_owned(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let entry = canonical_field_blob(FieldBlobEntry {
        network_schema_id: 0,
        type_id: 0xF00D_0004,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 16,
        blob_alignment: 1,
        fields: vec![FieldEntry {
            replication: Default::default(),
            type_tag: FIELD_TAG_NODE_REF,
            ecs_offset: 0,
            name: "Nested.Target".to_owned(),
            aliases: vec![],
        }],
        dynamic_fields: vec![
            dynamic("NodeSet", DynamicFieldKind::Set, FIELD_TAG_NODE_REF, 0, 0),
            dynamic(
                "NodesByName",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_STRING,
                FIELD_TAG_NODE_REF,
            ),
            dynamic(
                "NodesById",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_I32,
                FIELD_TAG_NODE_REF,
            ),
            dynamic("AssetSet", DynamicFieldKind::Set, FIELD_TAG_ASSET_REF, 0, 0),
            dynamic(
                "AssetsByName",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_STRING,
                FIELD_TAG_ASSET_REF,
            ),
            DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Array,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "AggregateArray".to_owned(),
                aliases: vec![],
                element_layout: vec![
                    AggregateLeaf {
                        path: "Target".to_owned(),
                        tag: FIELD_TAG_NODE_REF,
                        aliases: vec![],
                    },
                    AggregateLeaf {
                        path: "Weight".to_owned(),
                        tag: DYNAMIC_TAG_F32,
                        aliases: vec![],
                    },
                ],
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Set,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "AggregateSet".to_owned(),
                aliases: vec![],
                element_layout: vec![AggregateLeaf {
                    path: "Nested.Target".to_owned(),
                    tag: FIELD_TAG_NODE_REF,
                    aliases: vec![],
                }],
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_AGGREGATE,
                value_tag: DYNAMIC_TAG_AGGREGATE,
                name: "AggregateMap".to_owned(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: vec![AggregateLeaf {
                    path: "Target".to_owned(),
                    tag: FIELD_TAG_NODE_REF,
                    aliases: vec![],
                }],
                value_layout: vec![AggregateLeaf {
                    path: "Nested.Target".to_owned(),
                    tag: FIELD_TAG_NODE_REF,
                    aliases: vec![],
                }],
            },
        ],
        default_blob: vec![0; 16],
        dynamic_defaults: Vec::new(),
    });
    let mut field_map = FieldMapResource::from_entries(vec![entry]);
    field_map.register_name("MapSetRefs".to_owned(), 0xF00D_0004);

    let mut world = setup_world();
    world.insert_resource(field_map);

    let authored = Uuid::parse_str("00000000-0000-0000-0000-0000000000a1").unwrap();
    let spawned = Uuid::parse_str("10000000-0000-0000-0000-0000000000a1").unwrap();
    let external = Uuid::parse_str("00000000-0000-0000-0000-0000000000ff").unwrap();
    let mut remap = HashMap::new();
    remap.insert(authored, spawned);

    let mut fields: toml::Value = toml::from_str(&format!(
        r#"
Nested = {{ Target = "{authored}" }}
NodeSet = ["{authored}", "{external}", "not-a-uuid"]
NodesByName = {{ internal = "{authored}", external = "{external}" }}
NodesById = [[1, "{authored}"], [2, "{external}"]]
AssetSet = ["{authored}"]
AssetsByName = {{ asset = "{authored}" }}
AggregateArray = [{{ Target = "{authored}", Weight = 1.0 }}, {{ Target = "{external}", Weight = 2.0 }}]
AggregateSet = [{{ Nested = {{ Target = "{authored}" }} }}]
AggregateMap = [{{ Key = {{ Target = "{authored}" }}, Value = {{ Nested = {{ Target = "{authored}" }} }} }}]
"#
    ))
    .unwrap();

    remap_node_ref_fields(&world, "MapSetRefs", &mut fields, &remap);

    let table = fields.as_table().unwrap();
    assert_eq!(
        table["Nested"].as_table().unwrap()["Target"].as_str(),
        Some(spawned.to_string().as_str()),
        "dotted fixed node-ref metadata must traverse an authored nested TOML table"
    );
    let node_set = table["NodeSet"].as_array().unwrap();
    assert_eq!(node_set[0].as_str(), Some(spawned.to_string().as_str()));
    assert_eq!(node_set[1].as_str(), Some(external.to_string().as_str()));
    assert_eq!(node_set[2].as_str(), Some("not-a-uuid"));

    let by_name = table["NodesByName"].as_table().unwrap();
    assert_eq!(
        by_name["internal"].as_str(),
        Some(spawned.to_string().as_str())
    );
    assert_eq!(
        by_name["external"].as_str(),
        Some(external.to_string().as_str())
    );

    let by_id = table["NodesById"].as_array().unwrap();
    assert_eq!(by_id[0].as_array().unwrap()[0].as_integer(), Some(1));
    assert_eq!(
        by_id[0].as_array().unwrap()[1].as_str(),
        Some(spawned.to_string().as_str())
    );
    assert_eq!(
        by_id[1].as_array().unwrap()[1].as_str(),
        Some(external.to_string().as_str())
    );

    assert_eq!(
        table["AssetSet"].as_array().unwrap()[0].as_str(),
        Some(authored.to_string().as_str())
    );
    assert_eq!(
        table["AssetsByName"].as_table().unwrap()["asset"].as_str(),
        Some(authored.to_string().as_str())
    );

    let aggregate_array = table["AggregateArray"].as_array().unwrap();
    assert_eq!(
        aggregate_array[0].as_table().unwrap()["Target"].as_str(),
        Some(spawned.to_string().as_str())
    );
    assert_eq!(
        aggregate_array[1].as_table().unwrap()["Target"].as_str(),
        Some(external.to_string().as_str())
    );
    assert_eq!(
        aggregate_array[0].as_table().unwrap()["Weight"].as_float(),
        Some(1.0)
    );

    let aggregate_set = table["AggregateSet"].as_array().unwrap();
    assert_eq!(
        aggregate_set[0].as_table().unwrap()["Nested"]
            .as_table()
            .unwrap()["Target"]
            .as_str(),
        Some(spawned.to_string().as_str())
    );

    let aggregate_map = table["AggregateMap"].as_array().unwrap();
    let row = aggregate_map[0].as_table().unwrap();
    assert_eq!(
        row["Key"].as_table().unwrap()["Target"].as_str(),
        Some(spawned.to_string().as_str()),
        "aggregate dictionary keys may carry remapped node-ref leaves"
    );
    assert_eq!(
        row["Value"].as_table().unwrap()["Nested"]
            .as_table()
            .unwrap()["Target"]
            .as_str(),
        Some(spawned.to_string().as_str()),
        "aggregate dictionary values must remap nested node-ref leaves"
    );
}
