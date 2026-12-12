//! `OptionalEntityRefField` and `with_optional_entity_ref`: an authored node
//! id that resolves to a live entity when the component loads.

use acacia_binary::{Table, Value};
use acacia_core::Entity;
use acacia_ecs::World;

use super::{OptionalEntityRefField, with_optional_entity_ref};
use crate::node_component::DescriptorFieldGroup;
use crate::registry::NodeComponentDescriptor;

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
