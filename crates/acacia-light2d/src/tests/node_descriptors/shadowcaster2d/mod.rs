use super::*;
use acacia_ecs::World;
use acacia_node::NodeComponent;

const EXPECTED_KEYS: [&str; 1] = ["Shape"];

fn registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    register_shadow_caster2d_descriptor(&mut registry);
    registry
}

fn component_value(shape: Value) -> Value {
    let mut table = Table::new();
    table.insert("Shape".to_string(), shape);
    Value::Table(table)
}

fn point(x: Value, y: Value) -> Value {
    Value::Array(vec![x, y])
}

fn assert_exact_encoded_keys(value: &Value) {
    let keys: Vec<&str> = value
        .as_table()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, EXPECTED_KEYS);
}

fn assert_decode_error(value: Value, expected_message: &str) {
    let mut world = World::new();
    world.register_enableable_component::<ShadowCaster2D>(SCHEMA_NAME);
    let registry = registry();
    let entity = world.spawn();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();

    let error = (descriptor.deserialize_fn)(&mut world, entity, &value).unwrap_err();

    match error {
        NodeError::ComponentDeserialize { component, message } => {
            assert_eq!(component, SCHEMA_NAME);
            assert_eq!(message, expected_message);
        }
        other => panic!("expected component deserialize error, got {other}"),
    }
    assert!(world.get_component::<ShadowCaster2D>(entity).is_none());
}

#[test]
fn descriptor_round_trips_empty_shape() {
    let mut world = World::new();
    world.register_enableable_component::<ShadowCaster2D>("ShadowCaster2D");
    let mut registry = NodeComponentRegistry::new();
    register_shadow_caster2d_descriptor(&mut registry);

    let e = world.spawn();
    world.add_component(e, ShadowCaster2D::default());

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
        .unwrap()
        .unwrap();
    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    let c2 = world.get_component::<ShadowCaster2D>(loaded).unwrap();
    assert!(c2.shape.is_empty());
}

#[test]
fn descriptor_round_trips_polygon() {
    let mut world = World::new();
    world.register_enableable_component::<ShadowCaster2D>("ShadowCaster2D");
    let mut registry = NodeComponentRegistry::new();
    register_shadow_caster2d_descriptor(&mut registry);

    let shape = vec![
        Vec2::new(-1.0, -1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(0.0, 1.0),
    ];
    let e = world.spawn();
    world.add_component(
        e,
        ShadowCaster2D {
            shape: shape.clone(),
        },
    );

    let d = registry.get_by_name(SCHEMA_NAME).unwrap();
    let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
        .unwrap()
        .unwrap();
    let loaded = world.spawn();
    (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

    let c2 = world.get_component::<ShadowCaster2D>(loaded).unwrap();
    assert_eq!(c2.shape, shape);
}

#[test]
fn descriptor_round_trips_the_complete_authored_value() {
    let authored = component_value(Value::Array(vec![
        point(Value::Float(-1.25), Value::Float(2.5)),
        point(Value::Float(0.0), Value::Float(-4.0)),
    ]));
    let mut world = World::new();
    world.register_enableable_component::<ShadowCaster2D>(SCHEMA_NAME);
    let registry = registry();
    let entity = world.spawn();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();

    (descriptor.deserialize_fn)(&mut world, entity, &authored).unwrap();

    let shadow_caster = world.get_component::<ShadowCaster2D>(entity).unwrap();
    assert_eq!(
        shadow_caster.shape,
        vec![Vec2::new(-1.25, 2.5), Vec2::new(0.0, -4.0)]
    );

    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
    assert_exact_encoded_keys(&encoded);
    assert_eq!(encoded, authored);
}

#[test]
fn empty_table_decodes_to_the_exact_authored_default() {
    let mut world = World::new();
    world.register_enableable_component::<ShadowCaster2D>(SCHEMA_NAME);
    let registry = registry();
    let entity = world.spawn();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();

    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let shadow_caster = world.get_component::<ShadowCaster2D>(entity).unwrap();
    assert!(shadow_caster.shape.is_empty());

    let expected = component_value(Value::Array(Vec::new()));
    let default_value = ShadowCaster2D::default_component_value();
    assert_exact_encoded_keys(&default_value);
    assert_eq!(default_value, expected);
    assert_eq!(ShadowCaster2D::default().encode_component(), expected);
}

#[test]
fn integer_coordinates_decode_as_floats() {
    let authored = component_value(Value::Array(vec![point(
        Value::Integer(-2),
        Value::Integer(3),
    )]));
    let mut world = World::new();
    world.register_enableable_component::<ShadowCaster2D>(SCHEMA_NAME);
    let registry = registry();
    let entity = world.spawn();
    let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();

    (descriptor.deserialize_fn)(&mut world, entity, &authored).unwrap();

    let shadow_caster = world.get_component::<ShadowCaster2D>(entity).unwrap();
    assert_eq!(shadow_caster.shape, vec![Vec2::new(-2.0, 3.0)]);
}

#[test]
fn non_table_component_value_is_rejected_without_adding_component() {
    assert_decode_error(Value::Integer(1), "expected value table");
}

#[test]
fn non_array_shape_is_rejected_without_adding_component() {
    assert_decode_error(
        component_value(Value::String("triangle".to_string())),
        "field 'Shape' must be an array",
    );
}

#[test]
fn non_array_point_is_rejected_without_adding_component() {
    assert_decode_error(
        component_value(Value::Array(vec![Value::String("point".to_string())])),
        "shape[0] must be an array of [x, y]",
    );
}

#[test]
fn three_element_point_is_rejected_without_adding_component() {
    assert_decode_error(
        component_value(Value::Array(vec![Value::Array(vec![
            Value::Float(1.0),
            Value::Float(2.0),
            Value::Float(3.0),
        ])])),
        "shape[0] must have exactly 2 elements",
    );
}

#[test]
fn string_coordinate_is_rejected_without_adding_component() {
    assert_decode_error(
        component_value(Value::Array(vec![point(
            Value::String("left".to_string()),
            Value::Float(2.0),
        )])),
        "field 'shape[x]' must be a float",
    );
}
