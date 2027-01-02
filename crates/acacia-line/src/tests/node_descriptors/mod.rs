use acacia_core::{Color, Entity};
use acacia_ecs::World;
use acacia_node::NodePlugin;

use super::*;
use crate::plugin::LinePlugin;

fn load(world: &mut World, registry: &NodeComponentRegistry, name: &str, table: Table) -> Result<Entity, NodeError> {
    let entity = world.spawn();
    (registry.get_by_name(name).unwrap().deserialize_fn)(world, entity, &Value::Table(table))?;
    Ok(entity)
}

fn world_and_registry() -> (World, NodeComponentRegistry) {
    let mut world = World::new();
    world.register_component::<LineRenderer>("LineRenderer");
    world.register_component::<TrailRenderer>("TrailRenderer");
    let mut registry = NodeComponentRegistry::new();
    register_line_renderer_descriptor(&mut registry);
    register_trail_renderer_descriptor(&mut registry);
    (world, registry)
}

fn table(entries: &[(&str, Value)]) -> Table {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect()
}

fn floats(values: &[f64]) -> Value {
    Value::Array(values.iter().copied().map(Value::Float).collect())
}

#[test]
fn the_plugin_registers_both_descriptors_in_a_node_world() {
    let mut app = acacia_app::App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(LinePlugin);

    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("LineRenderer").is_some());
    assert!(registry.get_by_name("TrailRenderer").is_some());
}

#[test]
fn a_line_loads_what_it_saves() {
    let (mut world, registry) = world_and_registry();
    let authored = table(&[
        (
            "Points",
            Value::Array(vec![floats(&[0.0, 1.0, 2.0]), floats(&[3.0, 4.0, 5.0])]),
        ),
        ("StartWidth", Value::Float(0.5)),
        ("EndWidth", Value::Float(0.25)),
        ("StartColor", floats(&[1.0, 0.5, 0.0, 1.0])),
        ("EndColor", floats(&[0.0, 0.0, 1.0, 0.5])),
        ("CornerVertices", Value::Integer(3)),
        ("EndCapVertices", Value::Integer(4)),
        ("UseWorldSpace", Value::Boolean(false)),
        ("Alignment", Value::String("TransformZ".to_string())),
        ("TextureMode", Value::String("DistributePerSegment".to_string())),
        ("LoopLine", Value::Boolean(true)),
    ]);
    let entity = load(&mut world, &registry, "LineRenderer", authored.clone()).unwrap();

    let line = world.get_component::<LineRenderer>(entity).unwrap().clone();
    assert_eq!(line.points, [Vec3::new(0.0, 1.0, 2.0), Vec3::new(3.0, 4.0, 5.0)]);
    assert_eq!((line.start_width, line.end_width), (0.5, 0.25));
    assert_eq!(line.start_color, Color::new(1.0, 0.5, 0.0, 1.0));
    assert_eq!(line.end_color, Color::new(0.0, 0.0, 1.0, 0.5));
    assert_eq!((line.corner_vertices, line.end_cap_vertices), (3, 4));
    assert!(!line.use_world_space);
    assert_eq!(line.alignment, LineAlignment::TransformZ);
    assert_eq!(line.texture_mode, TextureMode::DistributePerSegment);
    assert!(line.loop_line);

    let serialize = registry
        .get_by_name("LineRenderer")
        .unwrap()
        .serialize_fn
        .clone()
        .unwrap();
    assert_eq!(serialize(&world, entity).unwrap(), Some(Value::Table(authored)));
}

#[test]
fn a_trail_loads_what_it_saves() {
    let (mut world, registry) = world_and_registry();
    let authored = table(&[
        ("Time", Value::Float(2.0)),
        ("MinVertexDistance", Value::Float(0.5)),
        ("StartWidth", Value::Float(0.75)),
        ("EndWidth", Value::Float(0.0)),
        ("StartColor", floats(&[1.0, 0.5, 0.0, 1.0])),
        ("EndColor", floats(&[0.0, 0.0, 1.0, 0.0])),
        ("CornerVertices", Value::Integer(1)),
        ("EndCapVertices", Value::Integer(2)),
        ("Alignment", Value::String("View".to_string())),
        ("TextureMode", Value::String("Tile".to_string())),
        ("Autodestruct", Value::Boolean(true)),
        ("Emitting", Value::Boolean(false)),
    ]);
    let entity = load(&mut world, &registry, "TrailRenderer", authored.clone()).unwrap();

    let trail = world.get_component::<TrailRenderer>(entity).unwrap().clone();
    assert_eq!((trail.time, trail.min_vertex_distance), (2.0, 0.5));
    assert_eq!((trail.start_width, trail.end_width), (0.75, 0.0));
    assert_eq!((trail.corner_vertices, trail.end_cap_vertices), (1, 2));
    assert_eq!(trail.texture_mode, TextureMode::Tile);
    assert!(trail.autodestruct && !trail.emitting);

    let serialize = registry
        .get_by_name("TrailRenderer")
        .unwrap()
        .serialize_fn
        .clone()
        .unwrap();
    assert_eq!(serialize(&world, entity).unwrap(), Some(Value::Table(authored)));
}

/// A component the editor adds starts as one a script adds.
#[test]
fn authored_defaults_are_the_component_defaults() {
    let default = |registry: &NodeComponentRegistry, name: &str| {
        registry.get_by_name(name).unwrap().default_fn.clone().unwrap()().unwrap()
    };
    let (_, registry) = world_and_registry();
    assert_eq!(
        default(&registry, "LineRenderer"),
        acacia_node::NodeComponent::encode_component(&LineRenderer::default())
    );
    assert_eq!(
        default(&registry, "TrailRenderer"),
        acacia_node::NodeComponent::encode_component(&TrailRenderer::default())
    );
}

#[test]
fn a_node_cannot_store_what_a_setter_refuses() {
    let (mut world, registry) = world_and_registry();
    let half = || Value::Float(0.5);
    let bad_color = || Value::Array(vec![half(), half(), half(), Value::Float(2.0)]);
    let nan_point = Value::Array(vec![Value::Array(vec![half(), Value::Float(f64::NAN), half()])]);
    let short_point = Value::Array(vec![Value::Array(vec![half(), half()])]);
    for (component, field, value, message) in [
        (
            "LineRenderer",
            "Points",
            nan_point,
            "Points: point 0 has a component that is NaN or infinite",
        ),
        ("LineRenderer", "Points", short_point, "Points[0]"),
        ("LineRenderer", "Points", half(), "list of positions"),
        ("LineRenderer", "StartWidth", Value::Float(-1.0), "StartWidth: a width"),
        ("LineRenderer", "EndWidth", Value::Float(-1.0), "EndWidth: a width"),
        (
            "LineRenderer",
            "StartColor",
            bad_color(),
            "'StartColor' must have channels in 0..=1",
        ),
        (
            "LineRenderer",
            "EndColor",
            bad_color(),
            "'EndColor' must have channels in 0..=1",
        ),
        ("LineRenderer", "Alignment", half(), "View or TransformZ"),
        ("TrailRenderer", "Time", Value::Float(-1.0), "Time: the time"),
        (
            "TrailRenderer",
            "MinVertexDistance",
            Value::Float(-1.0),
            "MinVertexDistance: the distance",
        ),
        ("TrailRenderer", "StartWidth", Value::Float(-1.0), "StartWidth: a width"),
        ("TrailRenderer", "EndWidth", Value::Float(-1.0), "EndWidth: a width"),
        (
            "TrailRenderer",
            "StartColor",
            bad_color(),
            "'StartColor' must have channels in 0..=1",
        ),
        (
            "TrailRenderer",
            "EndColor",
            bad_color(),
            "'EndColor' must have channels in 0..=1",
        ),
        ("TrailRenderer", "TextureMode", half(), "Stretch, Tile or"),
    ] {
        let error = load(&mut world, &registry, component, table(&[(field, value)]))
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{component}.{field}: {error}");
    }
}
