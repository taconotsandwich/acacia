use acacia_ecs::World;

use super::*;

fn atmosphere_table() -> acacia_binary::Table {
    acacia_binary::to_value(Atmosphere::default())
        .expect("Atmosphere serializes")
        .as_table()
        .expect("Atmosphere serializes as a table")
        .clone()
}

fn deserialize(table: acacia_binary::Table) -> Result<Atmosphere, String> {
    let mut world = World::new();
    world.register_component::<Atmosphere>("Atmosphere");
    let mut registry = NodeComponentRegistry::new();
    register_atmosphere_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Atmosphere").unwrap();

    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &acacia_binary::Value::Table(table))
        .map_err(|error| error.to_string())?;
    let atmosphere = world.get_component::<Atmosphere>(entity).unwrap().clone();
    Ok(atmosphere)
}

#[test]
fn every_serialized_field_is_authored() {
    let mut registry = NodeComponentRegistry::new();
    register_atmosphere_descriptor(&mut registry);
    let descriptor = registry.get_by_name("Atmosphere").unwrap();

    let mut authored: Vec<&str> = descriptor
        .component_descriptor
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut serialized: Vec<String> = atmosphere_table().keys().cloned().collect();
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
    register_atmosphere_descriptor(&mut registry);
    register_atmosphere_descriptor(&mut registry);

    assert!(registry.get_by_name("Atmosphere").is_some());
}

#[test]
fn an_authored_atmosphere_loads_through_its_descriptor() {
    let mut table = atmosphere_table();
    table.insert("haze".to_string(), acacia_binary::Value::Float(2.0));

    let atmosphere = deserialize(table).expect("a valid atmosphere loads");
    assert_eq!(
        atmosphere,
        Atmosphere {
            haze: 2.0,
            ..Atmosphere::default()
        }
    );
}

#[test]
fn an_authored_atmosphere_out_of_range_does_not_load() {
    let mut table = atmosphere_table();
    table.insert(
        "planet_radius".to_string(),
        acacia_binary::Value::Float(-1.0),
    );

    let error = deserialize(table).expect_err("a negative radius must not load");
    assert!(error.contains("planet_radius"), "{error}");
}
