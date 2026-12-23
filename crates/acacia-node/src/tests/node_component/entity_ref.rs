//! `OptionalEntityRefField`, `with_optional_entity_ref` and
//! `with_entity_ref_list`: authored node ids that resolve to live entities
//! when the component loads.

use alloc::sync::Arc;

use acacia_binary::{Table, Value};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;

use super::{OptionalEntityRefField, with_entity_ref_list, with_optional_entity_ref};
use crate::node_component::DescriptorFieldGroup;
use crate::registry::{DefaultFn, DeserializeFn, NodeComponentDescriptor, SerializeFn};

const TARGET_ID: uuid::Uuid = uuid::Uuid::from_u128(0x0f1e_2d3c_4b5a_4978_8695_a4b3_c2d1_e0f1);
const SECOND_ID: uuid::Uuid = uuid::Uuid::from_u128(0x1a2b_3c4d_5e6f_4a7b_8c9d_0e1f_2a3b_4c5d);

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

#[derive(Debug, Clone, Default, PartialEq, acacia_ecs::Component)]
struct ListProbe {
    #[entities]
    targets: Vec<Entity>,
}

/// A registration whose own codec carries no list, so every listed id the
/// tests see comes from `with_entity_ref_list`.
fn listed_registration() -> NodeComponentDescriptor {
    let deserialize: DeserializeFn = Arc::new(|world, entity, _value| {
        world.add_component(entity, ListProbe::default());
        Ok(())
    });
    let serialize: SerializeFn = Arc::new(|world, entity| {
        let probe = world.get_component::<ListProbe>(entity);
        Ok(probe.map(|_| Value::Table(Table::new())))
    });
    let default: DefaultFn = Arc::new(|| Ok(Value::Table(Table::new())));
    let type_id = ComponentTypeId::of::<ListProbe>();
    let registration = NodeComponentDescriptor::new("ListProbe", type_id, deserialize, Vec::new())
        .with_authoring(serialize, Some(default));
    with_entity_ref_list::<ListProbe>(
        registration,
        "Targets",
        |probe| probe.targets.as_slice(),
        |probe, targets| probe.targets = targets,
    )
}

fn list_world() -> (World, Entity, Entity) {
    let mut world = World::new();
    world.register_component::<ListProbe>("ListProbe");
    let first = world.spawn();
    world.assign_specific_id(first, TARGET_ID);
    let second = world.spawn();
    world.assign_specific_id(second, SECOND_ID);
    (world, first, second)
}

fn targets_table(targets: Value) -> Value {
    let mut table = Table::new();
    table.insert("Targets".to_string(), targets);
    Value::Table(table)
}

fn authored_list(ids: &[String]) -> Value {
    targets_table(Value::Array(ids.iter().cloned().map(Value::String).collect()))
}

fn load_list(world: &mut World, authored: &Value) -> Result<Entity, crate::error::NodeError> {
    let holder = world.spawn();
    let registration = listed_registration();
    (registration.deserialize_fn)(world, holder, authored)?;
    Ok(holder)
}

fn save_list(world: &mut World, targets: Vec<Entity>) -> Value {
    let holder = world.spawn();
    world.add_component(holder, ListProbe { targets });
    let serialize = listed_registration().serialize_fn.unwrap();
    serialize(world, holder).unwrap().unwrap()
}

fn listed(world: &World, holder: Entity) -> Vec<Entity> {
    world.get_component::<ListProbe>(holder).unwrap().targets.clone()
}

#[test]
fn saving_a_list_writes_each_listed_node_id_in_list_order() {
    let (mut world, first, second) = list_world();
    let unsaved = world.spawn();

    let saved = save_list(&mut world, vec![second, unsaved, first]);

    let expected = [SECOND_ID, TARGET_ID].map(|id| id.hyphenated().to_string());
    assert_eq!(saved, authored_list(&expected));
}

#[test]
fn loading_a_list_resolves_each_node_id_in_authored_order() {
    let (mut world, first, second) = list_world();
    let ids = [
        SECOND_ID.to_string(),
        String::new(),
        uuid::Uuid::nil().to_string(),
        TARGET_ID.to_string(),
    ];

    let holder = load_list(&mut world, &authored_list(&ids)).unwrap();

    assert_eq!(listed(&world, holder), vec![second, first]);
}

#[test]
fn a_saved_list_loads_back_to_the_same_entities() {
    let (mut world, first, second) = list_world();
    let saved = save_list(&mut world, vec![first, second]);

    let loaded = load_list(&mut world, &saved).unwrap();

    assert_eq!(listed(&world, loaded), vec![first, second]);
}

#[test]
fn an_empty_or_absent_list_loads_as_no_references() {
    let (mut world, _, _) = list_world();

    let empty = load_list(&mut world, &authored_list(&[])).unwrap();
    let absent = load_list(&mut world, &Value::Table(Table::new())).unwrap();

    assert_eq!(listed(&world, empty), Vec::<Entity>::new());
    assert_eq!(listed(&world, absent), Vec::<Entity>::new());
}

#[test]
fn an_empty_list_saves_as_an_empty_array() {
    let (mut world, _, _) = list_world();

    let saved = save_list(&mut world, Vec::new());

    assert_eq!(saved, targets_table(Value::Array(Vec::new())));
}

#[test]
fn the_default_value_holds_an_empty_list() {
    let default = listed_registration().default_fn.unwrap();

    assert_eq!(default().unwrap(), targets_table(Value::Array(Vec::new())));
}

#[test]
fn a_repeated_node_id_stays_repeated() {
    let (mut world, first, _) = list_world();
    let ids = [TARGET_ID.to_string(), TARGET_ID.to_string()];

    let holder = load_list(&mut world, &authored_list(&ids)).unwrap();

    assert_eq!(listed(&world, holder), vec![first, first]);
}

#[test]
fn loading_a_list_fails_when_one_node_id_names_no_live_node() {
    let mut world = World::new();
    world.register_component::<ListProbe>("ListProbe");
    let first = world.spawn();
    world.assign_specific_id(first, TARGET_ID);
    let holder = world.spawn();
    let authored = authored_list(&[TARGET_ID.to_string(), SECOND_ID.to_string()]);

    let registration = listed_registration();
    let error = (registration.deserialize_fn)(&mut world, holder, &authored).unwrap_err();

    assert_eq!(
        error.to_string(),
        "component deserialization error: ListProbe: field 'Targets' does not resolve to a node"
    );
    assert!(world.get_component::<ListProbe>(holder).is_none());
}

#[test]
fn a_list_must_hold_uuid_strings() {
    let (mut world, _, _) = list_world();

    for authored in [
        targets_table(Value::Array(vec![Value::Integer(7)])),
        targets_table(Value::String(TARGET_ID.to_string())),
    ] {
        let error = load_list(&mut world, &authored).unwrap_err();
        assert_eq!(
            error.to_string(),
            "component deserialization error: ListProbe: field 'Targets' must be an array of node id strings"
        );
    }

    let error = load_list(&mut world, &authored_list(&["not-a-node".to_string()])).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("component deserialization error: ListProbe: field 'Targets' has invalid UUID: "),
        "{error}"
    );
}
