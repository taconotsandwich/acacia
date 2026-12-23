//! `OptionalEntityRefField` and `with_optional_entity_ref`: an authored node
//! id that resolves to a live entity when the component loads.

use acacia_binary::{Table, Value};
use acacia_core::Entity;
use acacia_ecs::World;

use super::{OptionalEntityRefField, with_optional_entity_ref};
use crate::load::components::load_node_with_resolver;
use crate::node_component::DescriptorFieldGroup;
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};
use crate::{NodeFile, NodeInstanceResolver};

const TARGET_ID: uuid::Uuid = uuid::Uuid::from_u128(0x0f1e_2d3c_4b5a_4978_8695_a4b3_c2d1_e0f1);

#[derive(Debug, Clone, PartialEq, crate::NodeComponent, acacia_ecs::Component)]
#[node_component(key = "acacia.test.AnchorProbe", name = "AnchorProbe", category = Core)]
struct AnchorProbe {
    #[node_component(rename = "Anchor", group = OptionalEntityRefField)]
    #[entities]
    anchor: Option<Entity>,
}

fn anchored_registration() -> NodeComponentDescriptor {
    with_optional_entity_ref::<AnchorProbe>(
        AnchorProbe::node_component_registration(),
        "Anchor",
        |probe| probe.anchor,
        |probe, anchor| probe.anchor = anchor,
    )
}

fn anchor_table(anchor: Value) -> Table {
    let mut table = Table::new();
    table.insert("Anchor".to_string(), anchor);
    table
}

fn decode(anchor: Option<Value>) -> Result<Option<Entity>, crate::error::NodeError> {
    let table = anchor.map(anchor_table).unwrap_or_default();
    OptionalEntityRefField::decode_group("AnchorProbe", "Anchor", &table)
}

#[test]
fn an_authored_node_id_must_be_a_uuid_string() {
    let error = decode(Some(Value::Integer(7))).unwrap_err();
    assert_eq!(
        error.to_string(),
        "component deserialization error: AnchorProbe: field 'Anchor' must be a node id string"
    );

    let error = decode(Some(Value::String("not-a-node".to_string()))).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("component deserialization error: AnchorProbe: field 'Anchor' has invalid UUID: "),
        "{error}"
    );
}

#[test]
fn an_absent_blank_or_nil_node_id_decodes_as_unassigned() {
    for anchor in [
        None,
        Some(Value::String(String::new())),
        Some(Value::String("  ".to_string())),
        Some(Value::String(uuid::Uuid::nil().to_string())),
        Some(Value::String(TARGET_ID.to_string())),
    ] {
        assert_eq!(decode(anchor).unwrap(), None);
    }
}

#[test]
fn loading_resolves_an_authored_node_id_to_its_live_entity() {
    let mut world = World::new();
    world.register_component::<AnchorProbe>("AnchorProbe");
    let target = world.spawn();
    world.assign_specific_id(target, TARGET_ID);
    let holder = world.spawn();

    let registration = anchored_registration();
    let authored = Value::Table(anchor_table(Value::String(TARGET_ID.hyphenated().to_string())));
    (registration.deserialize_fn)(&mut world, holder, &authored).unwrap();

    assert_eq!(world.get_component::<AnchorProbe>(holder).unwrap().anchor, Some(target));
}

#[test]
fn loading_fails_when_the_node_id_names_no_live_node() {
    let mut world = World::new();
    world.register_component::<AnchorProbe>("AnchorProbe");
    let holder = world.spawn();

    let registration = anchored_registration();
    let authored = Value::Table(anchor_table(Value::String(TARGET_ID.to_string())));
    let error = (registration.deserialize_fn)(&mut world, holder, &authored).unwrap_err();

    assert_eq!(
        error.to_string(),
        "component deserialization error: AnchorProbe: field 'Anchor' does not resolve to a node"
    );
    assert!(world.get_component::<AnchorProbe>(holder).is_none());
}

const HOLDER_ID: uuid::Uuid = uuid::Uuid::from_u128(0x0f1e_2d3c_4b5a_4978_8695_a4b3_c2d1_e0f2);

fn anchored_world() -> (World, NodeComponentRegistry) {
    let mut world = World::new();
    crate::register_node_runtime_components(&mut world);
    world.register_component::<AnchorProbe>("AnchorProbe");
    let mut registry = NodeComponentRegistry::new();
    registry.register_custom(anchored_registration());
    (world, registry)
}

/// A holder whose component names its child as its anchor.
fn anchored_file(anchor: uuid::Uuid) -> NodeFile {
    crate::parse_node_file(&format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Anchored"
format_version = {format}

[[node]]
id = "{HOLDER_ID}"
name = "Holder"
dimension = "general"

[node.components.AnchorProbe]
Anchor = "{anchor}"

[[node]]
id = "{TARGET_ID}"
name = "Target"
dimension = "general"
parent = "{HOLDER_ID}"
"#,
        format = crate::NODE_FILE_FORMAT,
    ))
    .unwrap()
}

fn canonical(file: &NodeFile, registry: &NodeComponentRegistry) -> NodeFile {
    let (file, issues) = crate::canonicalize_node_components(file, registry);
    assert_eq!(issues, Vec::<String>::new());
    file
}

#[test]
fn every_spawned_copy_of_a_file_refers_to_its_own_nodes() {
    let (mut world, registry) = anchored_world();
    let authored = anchored_file(TARGET_ID);
    for file in [canonical(&authored, &registry), authored] {
        for _ in 0..2 {
            let spawned =
                crate::instantiate_node_file_with_sources(&mut world, &registry, &file, Default::default()).unwrap();
            let holder = spawned.source_entities[&HOLDER_ID];
            assert_eq!(
                world.get_component::<AnchorProbe>(holder).unwrap().anchor,
                Some(spawned.source_entities[&TARGET_ID]),
            );
        }
    }
}

#[test]
fn a_spawned_copy_keeps_a_reference_to_a_node_outside_its_file() {
    let (mut world, registry) = anchored_world();
    let outside = world.spawn();
    let outside_id = world.assign_id(outside);

    let file = anchored_file(outside_id);
    let spawned = crate::instantiate_node_file_with_sources(&mut world, &registry, &file, Default::default()).unwrap();

    let holder = spawned.source_entities[&HOLDER_ID];
    assert_eq!(
        world.get_component::<AnchorProbe>(holder).unwrap().anchor,
        Some(outside)
    );
}

struct OneSource(NodeFile);

impl NodeInstanceResolver for OneSource {
    fn resolve(&mut self, _source_path: &str) -> Result<NodeFile, crate::NodeError> {
        Ok(self.0.clone())
    }
}

#[test]
fn every_placed_instance_refers_to_its_own_nodes() {
    const PLACED: [uuid::Uuid; 2] = [uuid::Uuid::from_u128(0xA1), uuid::Uuid::from_u128(0xA2)];
    let scene = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000002"
name = "Scene"
format_version = {format}

[[node]]
id = "{first}"
name = "First"
dimension = "general"
instance = "anchored.acacia"

[[node]]
id = "{second}"
name = "Second"
dimension = "general"
instance = "anchored.acacia"
"#,
        format = crate::NODE_FILE_FORMAT,
        first = PLACED[0],
        second = PLACED[1],
    );
    let (_, registry) = anchored_world();
    let authored = anchored_file(TARGET_ID);
    for source in [canonical(&authored, &registry), authored] {
        let (mut world, registry) = anchored_world();
        load_node_with_resolver(&mut world, &registry, &scene, &mut OneSource(source)).unwrap();
        for instance in PLACED {
            let holder = world.lookup_by_id(instance).unwrap();
            let target = world
                .lookup_by_id(crate::remap_descendant_id(instance, TARGET_ID))
                .unwrap();
            assert_eq!(world.get_component::<AnchorProbe>(holder).unwrap().anchor, Some(target));
        }
    }
}
