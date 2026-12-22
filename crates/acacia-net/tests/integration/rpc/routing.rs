//! Which clients a script's client RPC reaches, and when a server RPC runs.
//!
//! Each client RPC is followed by one to every client. Calls to one client keep their order, so
//! once that last call arrived, everything the client was sent before it has arrived too.

use std::sync::Arc;

use acacia_ecs::{Entity, WorldAccess};
use acacia_net::NetError;
use acacia_net::interest::InterestTracker;
use acacia_net::replication::script::NativeScriptReplication;
use acacia_net::replication::{
    EcsIrReplicationStatus, NetworkEntityMappings, NetworkEntityRegistry, NetworkScriptCommands,
    ReplicationBridgeSession, set_network_owner,
};
use acacia_net::rpc::ScriptRpcInbox;
use acacia_script_fields::PendingScriptFields;
use acacia_script_host::access::{EventAccessRegistry, ResourceAccessRegistry};
use acacia_script_host::ctx::ScriptSeams;
use acacia_script_host::lifecycle::NativeScriptStates;
use acacia_script_rs::script::ScriptCtx;
use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};

use crate::script_support::Player;
use crate::script_support::session::{ScriptParty, Side};

const OWNER: usize = 0;
const CLIENTS: usize = 3;

/// The call under test, and the call to every client that follows it.
const CALL: u32 = 1;
const LAST: u32 = 2;

/// Three clients that hold a replica of one entity, which the first of them owns.
fn connect() -> (ScriptParty, Entity) {
    let mut party = ScriptParty::connect(CLIENTS as u16);
    let world = &mut party.server.app.world;
    let entity = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.scripts.insert(
        concat!(env!("CARGO_CRATE_NAME"), "::Player").into(),
        acacia_binary::binary_value::encode_table(&Default::default()).unwrap(),
    );
    world.add_component(entity, pending);
    set_network_owner(world, entity, Some(party.clients[OWNER].conn)).unwrap();
    party.server.attach_scripts();
    assert!(
        party.pump_until(|party| (0..CLIENTS).all(|client| party.replica(client, entity).is_some())),
        "every client must hold a replica before a call is sent"
    );
    (party, entity)
}

/// Sends from a script callback on `entity`, through the sender the RPC attribute generated.
fn send(side: &mut Side, entity: Entity, send: impl FnOnce(&ScriptCtx<'_>) -> Result<(), NetError>) {
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<EcsIrReplicationStatus>();
    resources.register::<InterestTracker>();
    resources.register::<NativeScriptReplication>();
    resources.register::<NativeScriptStates>();
    resources.register::<NetworkEntityMappings>();
    resources.register::<NetworkEntityRegistry>();
    resources.register::<NetworkScriptCommands>();
    resources.register::<ReplicationBridgeSession>();
    resources.register::<ScriptRpcInbox>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()));
    let world = &mut side.app.world;
    let mut scope = DeferredWorldScope::enter(world);
    let ctx = acacia_script_host::engine::new_script_ctx(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(scope.world()),
        &seams,
    );
    send(&ctx).unwrap();
    drop(ctx);
    scope.commit();
    flush_core_commands(world);
}

/// The calls one client's replica received, in order.
fn received(party: &ScriptParty, client: usize, entity: Entity) -> Vec<u32> {
    let replica = party.replica(client, entity).unwrap();
    party.clients[client].side.read(replica).received
}

/// Sends `call`, then a call to every client, and returns what each client received.
fn deliver(
    party: &mut ScriptParty,
    entity: Entity,
    call: impl FnOnce(&ScriptCtx<'_>) -> Result<(), NetError>,
) -> [Vec<u32>; CLIENTS] {
    send(&mut party.server, entity, call);
    send(&mut party.server, entity, |ctx| Player::send_tell_all(ctx, LAST));
    assert!(
        party.pump_until(|party| (0..CLIENTS).all(|client| received(party, client, entity).contains(&LAST))),
        "the last call must reach every client"
    );
    std::array::from_fn(|client| received(party, client, entity))
}

#[test]
fn a_call_to_all_reaches_every_client() {
    let (mut party, entity) = connect();
    let received = deliver(&mut party, entity, |ctx| Player::send_tell_all(ctx, CALL));
    assert_eq!(received, [[CALL, LAST], [CALL, LAST], [CALL, LAST]]);
}

#[test]
fn a_call_to_the_owner_reaches_only_the_owner() {
    let (mut party, entity) = connect();
    let received = deliver(&mut party, entity, |ctx| Player::send_tell_owner(ctx, CALL));
    assert_eq!(received, [vec![CALL, LAST], vec![LAST], vec![LAST]]);
}

#[test]
fn a_call_to_others_reaches_every_client_but_the_owner() {
    let (mut party, entity) = connect();
    let received = deliver(&mut party, entity, |ctx| Player::send_tell_others(ctx, CALL));
    assert_eq!(received, [vec![LAST], vec![CALL, LAST], vec![CALL, LAST]]);
}

#[test]
fn a_call_to_a_single_peer_reaches_only_that_peer() {
    for chosen in 0..CLIENTS {
        let (mut party, entity) = connect();
        let peer = party.clients[chosen].conn;
        let received = deliver(&mut party, entity, |ctx| Player::send_tell_single(ctx, CALL, peer));
        for (client, calls) in received.into_iter().enumerate() {
            let expected = if client == chosen { vec![CALL, LAST] } else { vec![LAST] };
            assert_eq!(calls, expected, "client {client}, call to client {chosen}");
        }
    }
}

#[test]
fn a_server_call_runs_in_the_servers_next_tick() {
    let (mut party, entity) = connect();
    let replica = party.replica(OWNER, entity).unwrap();
    let owner = &mut party.clients[OWNER].side;
    send(owner, replica, |ctx| Player::send_ask_server(ctx, CALL));
    owner.app.update();
    assert!(party.server.read(entity).received.is_empty());
    party.server.app.update();
    assert_eq!(party.server.read(entity).received, [CALL]);
}
