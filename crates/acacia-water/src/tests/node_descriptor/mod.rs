use acacia_ecs::World;

use super::*;
use crate::WaterKind;

fn surface_table() -> acacia_binary::Table {
    acacia_binary::to_value(WaterSurface::default())
        .expect("WaterSurface serializes")
        .as_table()
        .expect("WaterSurface serializes as a table")
        .clone()
}

fn deserialize(table: acacia_binary::Table) -> Result<WaterSurface, String> {
    let mut world = World::new();
    world.register_component::<WaterSurface>("WaterSurface");
    let mut registry = NodeComponentRegistry::new();
    register_water_surface_descriptor(&mut registry);
    let descriptor = registry.get_by_name("WaterSurface").unwrap();

    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
        .map_err(|error| error.to_string())?;
    let surface = world.get_component::<WaterSurface>(entity).unwrap().clone();
    Ok(surface)
}

#[test]
fn every_serialized_field_is_authored() {
    let mut registry = NodeComponentRegistry::new();
    register_water_surface_descriptor(&mut registry);
    let descriptor = registry.get_by_name("WaterSurface").unwrap();

    let mut authored: Vec<&str> = descriptor
        .component_descriptor
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut serialized: Vec<String> = surface_table().keys().cloned().collect();
    authored.sort_unstable();
    serialized.sort_unstable();
    assert_eq!(authored, serialized);
    assert_eq!(
        descriptor.component_descriptor.dimension,
        desc::ComponentDimension::Requires3D
    );
}

#[test]
fn registering_twice_keeps_one_descriptor() {
    let mut registry = NodeComponentRegistry::new();
    register_water_surface_descriptor(&mut registry);
    register_water_surface_descriptor(&mut registry);

    assert!(registry.get_by_name("WaterSurface").is_some());
}

#[test]
fn an_authored_lake_loads_through_its_descriptor() {
    let mut table = surface_table();
    table.insert(
        "kind".to_string(),
        acacia_binary::Value::String("lake".to_string()),
    );
    table.insert("seed".to_string(), acacia_binary::Value::Integer(9));

    let surface = deserialize(table).expect("a valid lake loads");
    assert_eq!(
        surface,
        WaterSurface {
            kind: WaterKind::Lake,
            seed: 9,
            ..WaterSurface::default()
        }
    );
}

#[test]
fn an_authored_surface_out_of_range_does_not_load() {
    let mut table = surface_table();
    table.insert("fetch".to_string(), acacia_binary::Value::Float(0.0));

    let error = deserialize(table).expect_err("a zero fetch must not load");
    assert!(error.contains("fetch"), "{error}");
}
