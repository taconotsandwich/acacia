//! A server validates an owned Rust script before the script's state replicates.

use acacia_app::App;
use acacia_ecs::Component;
use acacia_net::authority::{register_default_validators, run_validation_once};
use acacia_net::{
    NetworkValidator, ValidationBaseline, ValidationCtx, ValidationStats, ValidatorRegistry, Velocity, ViolationKind,
};

use super::*;
use crate::script_support::session::run_scripts;
use crate::script_support::{Fixture, PEER, Player};

const DT: f32 = 1.0 / 60.0;
const MAX_HEALTH: i32 = 100;

/// How many ticks a test watches the client for.
const WATCHED_TICKS: usize = 20;

/// Lowers the health its entity's script may have.
#[derive(Clone, Copy, Component)]
struct HealthCap(i32);

fn health_cap(ctx: &ValidationCtx<'_>) -> i32 {
    ctx.world
        .get_component::<HealthCap>(ctx.entity)
        .map_or(MAX_HEALTH, |cap| cap.0)
}

/// Health above the cap is clamped to it, and negative health is refused.
impl NetworkValidator for Player {
    fn validate(&self, _prev: &Self, _dt: f32, ctx: &ValidationCtx<'_>) -> Result<(), ViolationKind> {
        if self.health < 0 {
            Err(ViolationKind::Other("negative health"))
        } else if self.health > health_cap(ctx) {
            Err(ViolationKind::HealthRange)
        } else {
            Ok(())
        }
    }

    fn clamp(&self, _prev: &Self, ctx: &ValidationCtx<'_>) -> Self {
        Self {
            health: health_cap(ctx),
            ..self.clone()
        }
    }
}

/// Which of the server's two plugins is added first.
#[derive(Clone, Copy, Debug)]
enum First {
    Authority,
    Replication,
}

/// A session whose server validates `Player`.
fn connect(first: First) -> ScriptSession {
    connect_with(first, |_| {})
}

/// As [`connect`], and `install` adds to the server between its two plugins.
fn connect_with(first: First, install: fn(&mut App)) -> ScriptSession {
    let mut session = ScriptSession::connect(
        |server| {
            if let First::Authority = first {
                server.add_plugin(AuthorityPlugin::new());
                install(server);
            }
        },
        |_| {},
    );
    let server = &mut session.server.app;
    if let First::Replication = first {
        install(server);
        server.add_plugin(AuthorityPlugin::new());
    }
    server.world.resource_mut::<ValidatorRegistry>().register::<Player>();
    session
}

/// Spawns a script that the client owns, and ticks until the client holds its replica.
fn spawn_owned(session: &mut ScriptSession, health: i32) -> Entity {
    let entity = session.server.spawn(health);
    session.server.app.world.insert(entity, NetworkOwner(session.conn));
    assert!(
        session.pump_until(|session| replicated_health(session, entity) == Some(health)),
        "the owned script never reached the client"
    );
    entity
}

/// The health the client's replica has after each of the next ticks.
fn watch(session: &mut ScriptSession, entity: Entity) -> Vec<i32> {
    (0..WATCHED_TICKS)
        .map(|_| {
            session.tick();
            replicated_health(session, entity).expect("the replica stays alive")
        })
        .collect()
}

#[test]
fn a_client_never_sees_the_health_a_server_clamps() {
    for first in [First::Authority, First::Replication] {
        let mut session = connect(first);
        let entity = spawn_owned(&mut session, 40);

        session.server.set_health(entity, 900);
        let seen = watch(&mut session, entity);

        assert_eq!(session.server.read(entity).health, MAX_HEALTH, "{first:?} first");
        assert!(
            seen.iter().all(|health| [40, MAX_HEALTH].contains(health)),
            "{first:?} first: the client saw {seen:?}"
        );
        assert_eq!(seen.last(), Some(&MAX_HEALTH), "{first:?} first");
    }
}

#[test]
fn a_client_never_sees_the_health_a_server_refuses() {
    for first in [First::Authority, First::Replication] {
        let mut session = connect(first);
        let entity = spawn_owned(&mut session, 40);

        // An accepted value becomes the baseline that a refused one returns to.
        session.server.set_health(entity, 55);
        assert_eq!(watch(&mut session, entity).last(), Some(&55), "{first:?} first");

        session.server.set_health(entity, -5);
        let seen = watch(&mut session, entity);

        assert_eq!(session.server.read(entity).health, 55, "{first:?} first");
        assert_eq!(seen, [55; WATCHED_TICKS], "{first:?} first");
    }
}

/// The runner of late updates belongs to neither plugin, so the script sets alone say where it runs.
#[test]
fn a_client_never_sees_the_health_a_late_update_sets_out_of_range() {
    for first in [First::Authority, First::Replication] {
        let mut session = connect_with(first, run_scripts);
        let entity = spawn_owned(&mut session, 40);
        session.server.attach_scripts();

        session.server.set_late_health(entity, 900);
        let seen = watch(&mut session, entity);

        assert!(
            seen.iter().all(|health| [40, MAX_HEALTH].contains(health)),
            "{first:?} first: the client saw {seen:?}"
        );
        assert_eq!(seen.last(), Some(&MAX_HEALTH), "{first:?} first");
        assert_eq!(session.server.read(entity).health, MAX_HEALTH, "{first:?} first");
    }
}

/// Replication sends the scripts whose columns changed, so the validator's own write has to mark
/// one that nothing else wrote.
#[test]
fn a_clamp_of_a_script_that_nothing_else_wrote_reaches_the_client() {
    let mut session = connect(First::Authority);
    let entity = spawn_owned(&mut session, 80);
    session.server.app.world.insert(entity, HealthCap(MAX_HEALTH));
    assert_eq!(watch(&mut session, entity), [80; WATCHED_TICKS]);

    session
        .server
        .app
        .world
        .get_component_mut::<HealthCap>(entity)
        .unwrap()
        .0 = 60;

    assert_eq!(watch(&mut session, entity).last(), Some(&60));
}

/// A world with a validator for `Player`, for passes that need no session.
fn validated_fixture() -> Fixture {
    let mut fixture = Fixture::new(false);
    let mut validators = ValidatorRegistry::new();
    validators.register::<Player>();
    fixture.world.insert_resource(validators);
    fixture.world.insert_resource(ValidationBaseline::new());
    fixture.world.insert_resource(ValidationStats::default());
    fixture
}

fn spawn_owned_in(fixture: &mut Fixture, health: i32) -> Entity {
    let entity = fixture.spawn(health, false);
    fixture.world.insert(entity, NetworkOwner(PEER));
    entity
}

fn set_health_in(fixture: &mut Fixture, entity: Entity, health: i32) {
    let value = Player {
        health,
        ..fixture.read(entity)
    };
    fixture.write(entity, value);
}

#[test]
fn the_first_pass_over_a_script_only_records_its_baseline() {
    let mut fixture = validated_fixture();
    let entity = spawn_owned_in(&mut fixture, 900);

    run_validation_once(&mut fixture.world, DT);
    let baseline = fixture
        .world
        .resource::<ValidationBaseline>()
        .get_typed::<Player>(entity)
        .expect("the pass recorded a baseline");
    assert_eq!(baseline.health, 900);
    assert_eq!(fixture.read(entity).health, 900);
    assert_eq!(
        *fixture.world.resource::<ValidationStats>(),
        ValidationStats {
            passes: 1,
            owned_entities_seen: 1,
            validator_invocations: 1,
            baselines_seeded: 1,
            ..ValidationStats::default()
        }
    );

    run_validation_once(&mut fixture.world, DT);
    assert_eq!(fixture.read(entity).health, MAX_HEALTH);
    assert_eq!(fixture.world.resource::<ValidationStats>().clamped, 1);
}

#[test]
fn each_script_returns_to_its_own_baseline() {
    let mut fixture = validated_fixture();
    let first = spawn_owned_in(&mut fixture, 10);
    let second = spawn_owned_in(&mut fixture, 20);
    run_validation_once(&mut fixture.world, DT);

    set_health_in(&mut fixture, first, -1);
    set_health_in(&mut fixture, second, -1);
    run_validation_once(&mut fixture.world, DT);

    assert_eq!(fixture.read(first).health, 10);
    assert_eq!(fixture.read(second).health, 20);
}

#[test]
fn a_component_is_validated_beside_a_script() {
    let mut fixture = validated_fixture();
    register_default_validators(&mut fixture.world.resource_mut::<ValidatorRegistry>());
    let entity = spawn_owned_in(&mut fixture, 40);
    fixture.world.insert(entity, Velocity::new(Vec3::X));
    run_validation_once(&mut fixture.world, DT);

    set_health_in(&mut fixture, entity, 900);
    fixture.world.insert(entity, Velocity::new(Vec3::X * 1000.0));
    run_validation_once(&mut fixture.world, DT);

    assert_eq!(fixture.read(entity).health, MAX_HEALTH);
    // The default speed limit.
    assert_eq!(
        fixture.world.get_component::<Velocity>(entity).unwrap().linear,
        Vec3::X * 100.0
    );
    assert_eq!(fixture.world.resource::<ValidationStats>().clamped, 2);
}

#[test]
fn an_owned_entity_without_the_script_is_passed_over() {
    let mut fixture = validated_fixture();
    let entity = fixture.world.spawn();
    fixture.world.insert(entity, NetworkOwner(PEER));

    run_validation_once(&mut fixture.world, DT);

    assert!(fixture.world.resource::<ValidationBaseline>().is_empty());
    assert_eq!(fixture.world.resource::<ValidationStats>().missing_components, 1);
}
