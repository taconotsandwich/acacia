//! A client ends with the server's values when they change again before it has confirmed them.

use acacia_net::Velocity;
use glam::Vec3;

use super::*;
use crate::script_support::session::ScriptSession;

/// Enough ticks for a snapshot to reach the client and its confirmation to come back.
const SETTLED_TICKS: usize = 20;

fn settle(session: &mut ScriptSession) {
    for _ in 0..SETTLED_TICKS {
        session.tick();
    }
}

/// A session whose client has confirmed one script, and that script's entity on each side.
fn confirmed(health: i32) -> (ScriptSession, Entity, Entity) {
    let mut session = ScriptSession::connect(|_| {}, |_| {});
    let entity = session.server.spawn(health);
    settle(&mut session);
    let replica = session.replica(entity).expect("the client has a replica");
    assert_eq!(session.client.read(replica).health, health);
    (session, entity, replica)
}

/// The server sends each change before the client reads either.
#[test]
fn a_value_that_returns_before_it_is_confirmed_returns_on_the_client() {
    let (mut session, entity, replica) = confirmed(100);

    for health in [50, 100] {
        session.server.set_health(entity, health);
        session.server.app.update();
    }
    settle(&mut session);

    assert_eq!(session.client.read(replica).health, 100);
}

/// Each change undoes the other's field, so a client that kept a field of the first would differ.
#[test]
fn two_fields_that_cross_before_they_are_confirmed_converge() {
    let (mut session, entity, replica) = confirmed(0);

    for (health, inventory) in [(1, vec![0]), (0, vec![1])] {
        let value = Player {
            health,
            inventory,
            ..session.server.read(entity)
        };
        session.server.write(entity, value);
        session.server.app.update();
    }
    settle(&mut session);

    let seen = session.client.read(replica);
    assert_eq!((seen.health, seen.inventory), (0, vec![1]));
}

/// A component that the server adds moves the entity's script to another table.
#[test]
fn a_change_reaches_the_client_when_its_entity_gains_a_component() {
    let (mut session, entity, replica) = confirmed(100);

    session.server.set_health(entity, 50);
    session.server.app.world.insert(entity, Velocity::new(Vec3::X));
    settle(&mut session);
    assert_eq!(session.client.read(replica).health, 50);

    session.server.set_health(entity, 25);
    session.server.app.update();
    session.server.app.world.remove_component::<Velocity>(entity);
    settle(&mut session);
    assert_eq!(session.client.read(replica).health, 25);
}
