use std::num::NonZeroU64;

use acacia_core::Entity;
use acacia_net::replication::{EcsIrClientReplication, EcsIrServerReplication, NetworkEntityRegistry};

use super::*;

const VIEW_RADIUS: f32 = 50.0;

/// A session whose client sees what lies within `VIEW_RADIUS` of the origin.
fn connect() -> ScriptSession {
    let mut session = ScriptSession::connect(
        |server| {
            server.add_plugin(InterestPlugin::new(InterestTracker::new(InterestConfig::new(
                VIEW_RADIUS,
            ))));
        },
        |_| {},
    );
    let conn = session.conn;
    session
        .server
        .app
        .world
        .set_view(conn, Vec3::ZERO, VIEW_RADIUS)
        .unwrap();
    session
}

fn place(session: &mut ScriptSession, entity: Entity, x: f32) {
    session
        .server
        .app
        .world
        .track(entity, Vec3::new(x, 0.0, 0.0), NetworkVisibility::Spatial)
        .unwrap();
}

/// The health of the client's replica, if it has one.
fn replicated_health(session: &ScriptSession, entity: Entity) -> Option<i32> {
    session
        .replica(entity)
        .map(|replica| session.client.read(replica).health)
}

/// The newest batch the server sent, once the client applied it and the server received its
/// acknowledgment.
fn acknowledged_sequence(session: &mut ScriptSession) -> NonZeroU64 {
    let conn = session.conn;
    let sent = |session: &ScriptSession| {
        session
            .server
            .app
            .world
            .resource::<EcsIrServerReplication>()
            .last_retained_sequence(conn)
    };
    assert!(session.pump_until(|session| {
        let applied = session
            .client
            .app
            .world
            .resource::<EcsIrClientReplication>()
            .last_applied(session.upstream);
        applied.is_some() && applied == sent(session)
    }));
    let sequence = sent(session).unwrap();
    session.tick();
    let newly_acknowledged = session
        .server
        .app
        .world
        .resource_mut::<EcsIrServerReplication>()
        .acknowledge(conn, sequence)
        .unwrap();
    assert!(!newly_acknowledged, "the client's acknowledgment never arrived");
    sequence
}

#[test]
fn replication_plus_interest_gates_per_client() {
    let mut session = connect();
    let inside = session.server.spawn(100);
    let outside = session.server.spawn(50);
    place(&mut session, inside, 5.0);
    place(&mut session, outside, 1000.0);

    assert!(
        session.pump_until(|session| replicated_health(session, inside) == Some(100)),
        "the entity inside the radius never replicated"
    );
    let first_replica = session.replica(inside).unwrap();
    let network_id = |session: &ScriptSession, entity| {
        session
            .server
            .app
            .world
            .resource::<NetworkEntityRegistry>()
            .id_for(entity)
    };
    assert!(network_id(&session, outside).is_some());
    assert_eq!(session.replica(outside), None);

    place(&mut session, outside, 10.0);
    assert!(
        session.pump_until(|session| replicated_health(session, outside) == Some(50)),
        "the entity never replicated after it moved into the radius"
    );

    let stable_id = network_id(&session, inside);
    place(&mut session, inside, 1000.0);
    assert!(
        session.pump_until(|session| session.replica(inside).is_none()),
        "leaving the radius did not remove the replica"
    );
    assert!(!session.client.app.world.is_alive(first_replica));

    // Nothing changed while the entity was away, so only a full refresh can bring its state back.
    place(&mut session, inside, 5.0);
    assert!(
        session.pump_until(|session| replicated_health(session, inside) == Some(100)),
        "re-entering the radius did not restore the entity"
    );
    let returned = session.replica(inside).unwrap();
    assert_ne!(returned, first_replica);
    assert_eq!(network_id(&session, inside), stable_id);
    let returned = session.client.read(returned);
    assert_eq!(returned.name, "Acacia");
    assert_eq!(returned.inventory, [2, 3]);
}

#[test]
fn interest_reentry_refreshes_after_ack_advances_while_absent() {
    let mut session = connect();
    let leaver = session.server.spawn(100);
    let stayer = session.server.spawn(200);
    place(&mut session, leaver, 5.0);
    place(&mut session, stayer, 10.0);
    assert!(
        session.pump_until(|session| {
            replicated_health(session, leaver) == Some(100) && replicated_health(session, stayer) == Some(200)
        }),
        "the initial state never replicated"
    );
    acknowledged_sequence(&mut session);
    let first_replica = session.replica(leaver).unwrap();

    place(&mut session, leaver, 1000.0);
    assert!(
        session.pump_until(|session| session.replica(leaver).is_none()),
        "leaving the radius did not remove the replica"
    );
    assert!(!session.client.app.world.is_alive(first_replica));

    session.server.set_health(leaver, 125);
    let while_absent = acknowledged_sequence(&mut session);
    assert_eq!(session.replica(leaver), None);

    session.server.set_health(stayer, 225);
    assert!(
        session.pump_until(|session| replicated_health(session, stayer) == Some(225)),
        "the entity that stayed never received its update"
    );
    assert!(acknowledged_sequence(&mut session) > while_absent);

    place(&mut session, leaver, 5.0);
    assert!(
        session.pump_until(|session| replicated_health(session, leaver) == Some(125)),
        "the entity did not return with the value it took while absent"
    );
    let returned = session.replica(leaver).unwrap();
    assert_ne!(returned, first_replica);
    let returned = session.client.read(returned);
    assert_eq!(returned.name, "Acacia");
    assert_eq!(returned.inventory, [2, 3]);
}
