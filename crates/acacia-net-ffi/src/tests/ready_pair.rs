//! A server and a client that finished the replication handshake, for exports
//! that act on a ready peer.

use acacia_app::App;
use acacia_core::Entity;
use acacia_net::authority::NetworkOwner;
use acacia_net::core::net::{ConnectionId, SessionRole};
use acacia_net::engine::connection_id;
use acacia_net::replication::{NetworkEntityRegistry, ReplicationBridgeSession, ReplicationPlugin, ReplicationStatus};
use acacia_net::rpc::{ScriptRpcDirection, ScriptRpcInbox, ScriptRpcMethod};
use acacia_script_fields::GCHandle;
use acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint;
use acacia_script_fields::field_map::{FieldBlobEntry, FieldMapResource};
use acacia_scripting_core::ffi::access::ffi_entity;
use acacia_scripting_core::{
    CallbackMask, ManagedScriptEntry, ManagedScriptStore, ScriptSlot, ScriptTypeId, ScriptTypeMap,
};

/// The connection each side knows the other by.
pub(crate) const PEER: ConnectionId = connection_id(7);

/// The script type both sides register.
pub(crate) const SCRIPT_TYPE: u64 = 2;

/// The server RPC of [`SCRIPT_TYPE`] both sides register.
pub(crate) const SERVER_RPC: u64 = 1;

/// Two apps whose replication bridges the test joins by hand.
pub(crate) struct ReadyPair {
    pub(crate) server: App,
    pub(crate) client: App,
}

impl ReadyPair {
    pub(crate) fn new() -> Self {
        let mut pair = Self {
            server: app(SessionRole::Server),
            client: app(SessionRole::Client),
        };
        for _ in 0..4 {
            pair.server.update();
            transfer(&pair.server, &pair.client);
            pair.client_to_server();
        }
        for app in [&pair.server, &pair.client] {
            let status = app.world.resource::<ReplicationStatus>();
            assert!(status.peer_ready(PEER), "{status:?}");
        }
        pair
    }

    /// Runs a client frame and hands what it sent to the server.
    pub(crate) fn client_to_server(&mut self) {
        self.client.update();
        transfer(&self.client, &self.server);
    }
}

/// An entity [`PEER`] owns with a managed [`SCRIPT_TYPE`] on it, which keeps it
/// registered. The first one of each side has the same network id.
pub(crate) fn owned_entity(app: &mut App) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(entity, NetworkOwner(PEER));
    let slot = ScriptSlot::new(GCHandle(77), ffi_entity(entity).0, CallbackMask::NONE);
    app.world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE),
            ManagedScriptEntry::new(slot, Vec::new()),
            0,
        )
        .expect("attach the script");
    app.world
        .resource_mut::<NetworkEntityRegistry>()
        .reconcile([entity])
        .expect("register the entity");
    entity
}

fn app(role: SessionRole) -> App {
    let script_type = ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE);
    let entry = seal_script_layout_fingerprint(FieldBlobEntry {
        type_id: SCRIPT_TYPE,
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    })
    .expect("a script without fields has a valid layout");
    let mut types = ScriptTypeMap::new();
    types.register(
        script_type,
        "Game.RpcOnly".into(),
        entry.layout_fingerprint,
        CallbackMask::NONE,
    );

    let mut app = App::new();
    app.add_plugin(ReplicationPlugin);
    app.add_resource(types);
    app.add_resource(FieldMapResource::from_entries(vec![entry]));
    app.world
        .resource_mut::<ScriptRpcInbox>()
        .register(ScriptRpcMethod {
            id: SERVER_RPC,
            script_type: SCRIPT_TYPE,
            signature: 3,
            direction: ScriptRpcDirection::Server,
            require_owner: true,
            predict: false,
        })
        .expect("register the RPC");
    let bridge = app.world.resource::<ReplicationBridgeSession>();
    bridge.transition(role, 1).expect("start the bridge session");
    bridge.connect_peer(PEER).expect("connect the peer");
    drop(bridge);
    app
}

fn transfer(source: &App, target: &App) {
    let source = source.world.resource::<ReplicationBridgeSession>();
    let target = target.world.resource::<ReplicationBridgeSession>();
    while let Some(length) = source.next_outbound_len().expect("read the outbound queue") {
        let mut bytes = vec![0; length];
        let lease = source
            .lease_outbound_into(&mut bytes)
            .expect("lease the batch")
            .expect("a batch is queued");
        target.push_inbound(lease.peer, &bytes).expect("deliver the batch");
        source.complete_outbound(lease.id, true).expect("complete the batch");
    }
}
