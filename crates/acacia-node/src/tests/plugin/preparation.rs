//! `ScenePreparers`: the callbacks a load runs after it spawns, and the rollback
//! when one of them refuses the scene.

use crate::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_app::App;
use acacia_core::Resource;
use acacia_ecs::World;

use crate::{NodeError, NodePlugin, ScenePreparers, load_node_into_world};

#[derive(Default)]
struct Prepared(Vec<&'static str>);
impl Resource for Prepared {}

fn record(world: &mut World, step: &'static str) {
    if world.get_resource::<Prepared>().is_none() {
        world.insert_resource(Prepared::default());
    }
    world.resource_mut::<Prepared>().0.push(step);
}

fn first(world: &mut World) -> Result<(), Box<dyn core::error::Error + Send + Sync>> {
    record(world, "first");
    Ok(())
}

fn second(world: &mut World) -> Result<(), Box<dyn core::error::Error + Send + Sync>> {
    record(world, "second");
    Ok(())
}

fn refuse(world: &mut World) -> Result<(), Box<dyn core::error::Error + Send + Sync>> {
    record(world, "refuse");
    Err("the scene is not ready".into())
}

fn steps(world: &World) -> Vec<&'static str> {
    world
        .get_resource::<Prepared>()
        .map(|prepared| prepared.0.clone())
        .unwrap_or_default()
}

#[test]
fn prepare_runs_each_registered_preparer_once_in_registration_order() {
    let mut world = World::new();
    ScenePreparers::register(&mut world, first);
    ScenePreparers::register(&mut world, second);
    ScenePreparers::register(&mut world, first);

    ScenePreparers::prepare(&mut world).unwrap();

    assert_eq!(steps(&world), ["first", "second"]);
}

#[test]
fn a_refusing_preparer_fails_preparation_and_stops_the_rest() {
    let mut world = World::new();
    ScenePreparers::register(&mut world, refuse);
    ScenePreparers::register(&mut world, second);

    let error = ScenePreparers::prepare(&mut world).unwrap_err();

    assert!(
        matches!(&error, NodeError::Preparation(source) if source.to_string() == "the scene is not ready"),
        "{error:?}"
    );
    assert!(core::error::Error::source(&error).is_some());
    assert_eq!(steps(&world), ["refuse"]);
}

#[test]
fn a_refused_load_despawns_every_entity_it_spawned() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    ScenePreparers::register(&mut app.world, refuse);
    let node_id = uuid::Uuid::from_u128(0x5ce0_e000_0000_4000_8000_0000_0000_0001);
    let source = format!(
        r#"[node_file]
id = "{}"
name = "Refused"
format_version = {NODE_FORMAT}

[[node]]
id = "{node_id}"
name = "Root"
dimension = "general"
"#,
        uuid::Uuid::from_u128(0x5ce0_e000_0000_4000_8000_0000_0000_0002)
    );
    let alive_before = app.world.alive_count();

    let error = load_node_into_world(&mut app.world, &source).unwrap_err();

    assert!(matches!(error, NodeError::Preparation(_)), "{error:?}");
    assert!(app.world.lookup_by_id(node_id).is_none());
    assert_eq!(app.world.alive_count(), alive_before);
}
