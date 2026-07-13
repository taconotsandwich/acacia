use acacia_app::{App, Plugin};
use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_scripting_core::field_map::FieldMapResource;
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use acacia_scripting_core::{
    ManagedScriptStore, PendingScriptFields, ScriptMutationJournal, ScriptReferenceTable,
    ScriptTypeMap,
};
use std::collections::{HashMap, HashSet, VecDeque};

use crate::core::net::ConnectionId;

use super::bridge::{
    ReplicationBridgeError, ReplicationBridgeRole, ReplicationBridgeSession,
    MAX_REPLICATION_BRIDGE_BATCHES, MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER,
};
use super::ecs_ir_client::EcsIrClientReplication;
use super::ecs_ir_server::{EcsIrServerEmission, EcsIrServerError, EcsIrServerReplication};
use super::ecs_ir_wire::{
    decode_ecs_ir_message, encode_ecs_ir_message, EcsIrAck, EcsIrMessage, EcsIrWireError,
};
use super::entity::{NetworkEntityMappings, NetworkEntityRegistry, NetworkEntityRegistryDomain};
use super::schema::{SchemaGeneration, ScriptSchemaAccept, ScriptSchemaHandshake};
use super::script::{
    discover_script_replication_catalog, ScriptReplicationCatalog, ScriptReplicationError,
};

pub const ECS_IR_APPLY_SET: &str = "net_replication_apply";
pub const ECS_IR_EMIT_SET: &str = "net_replication_emit";
pub const MAX_ECS_IR_RUNTIME_ERROR_BYTES: usize = 1_024;
pub const MAX_PENDING_ECS_IR_REPLIES: usize = MAX_REPLICATION_BRIDGE_BATCHES;
pub const MAX_PENDING_ECS_IR_REPLIES_PER_PEER: usize = MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER;

#[derive(Default)]
pub struct EcsIrReplicationPlugin;

impl Plugin for EcsIrReplicationPlugin {
    fn build(&self, app: &mut App) {
        ensure_resource(app, ReplicationBridgeSession::new);
        ensure_resource(app, NetworkEntityMappings::new);
        ensure_resource(app, NetworkEntityRegistry::new);
        ensure_resource(app, EcsIrClientReplication::default);
        ensure_resource(app, EcsIrServerReplication::new);
        ensure_resource(app, ManagedScriptStore::new);
        ensure_resource(app, ScriptStorageEpoch::default);
        ensure_resource(app, ScriptMutationJournal::default);
        ensure_resource(app, EcsIrRuntimeState::default);
        ensure_resource(app, EcsIrReplicationStatus::default);

        PendingScriptFields::register(&mut app.world);
        ScriptReferenceTable::register(&mut app.world);

        if app.world.get_resource::<EcsIrRuntimeInstalled>().is_some() {
            return;
        }
        app.add_resource(EcsIrRuntimeInstalled);
        app.add_exclusive_system_to_set(Phase::EarlyUpdate, ECS_IR_APPLY_SET, ecs_ir_apply);
        app.add_exclusive_system_to_set(Phase::LateUpdate, ECS_IR_EMIT_SET, ecs_ir_emit);
        app.schedule
            .configure_set_order(Phase::EarlyUpdate, "net_drain", ECS_IR_APPLY_SET);
        app.schedule.configure_set_order(
            Phase::EarlyUpdate,
            "script_network_pump",
            ECS_IR_APPLY_SET,
        );
        app.schedule
            .configure_set_order(Phase::LateUpdate, "net_interest", ECS_IR_EMIT_SET);
        app.schedule
            .configure_set_order(Phase::LateUpdate, ECS_IR_EMIT_SET, "net_flush");
    }
}

fn ensure_resource<R>(app: &mut App, create: impl FnOnce() -> R)
where
    R: Resource,
{
    if app.world.get_resource::<R>().is_none() {
        app.add_resource(create());
    }
}

struct EcsIrRuntimeInstalled;

impl Resource for EcsIrRuntimeInstalled {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EcsIrReplicationStatus {
    role: ReplicationBridgeRole,
    bridge_generation: u64,
    catalog_revision: Option<u64>,
    connected_peers: usize,
    ready_peers: usize,
    terminal_disconnects: u64,
    last_error: Option<String>,
}

impl Default for EcsIrReplicationStatus {
    fn default() -> Self {
        Self {
            role: ReplicationBridgeRole::Offline,
            bridge_generation: 0,
            catalog_revision: None,
            connected_peers: 0,
            ready_peers: 0,
            terminal_disconnects: 0,
            last_error: None,
        }
    }
}

impl Resource for EcsIrReplicationStatus {}

impl EcsIrReplicationStatus {
    pub const fn role(&self) -> ReplicationBridgeRole {
        self.role
    }

    pub const fn bridge_generation(&self) -> u64 {
        self.bridge_generation
    }

    pub const fn catalog_revision(&self) -> Option<u64> {
        self.catalog_revision
    }

    pub const fn catalog_ready(&self) -> bool {
        self.catalog_revision.is_some()
    }

    pub const fn connected_peers(&self) -> usize {
        self.connected_peers
    }

    pub const fn ready_peers(&self) -> usize {
        self.ready_peers
    }

    pub const fn terminal_disconnects(&self) -> u64 {
        self.terminal_disconnects
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SessionIdentity {
    role: ReplicationBridgeRole,
    generation: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CatalogSourceIdentity {
    field_map_instance: u64,
    registration_revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PendingReply {
    SchemaAccept(ScriptSchemaAccept),
    Ack(EcsIrAck),
}

impl PendingReply {
    fn into_message(self) -> EcsIrMessage {
        match self {
            Self::SchemaAccept(acceptance) => EcsIrMessage::SchemaAccept(acceptance),
            Self::Ack(ack) => EcsIrMessage::Ack(ack),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PendingPeerReply {
    peer: ConnectionId,
    reply: PendingReply,
}

#[derive(Default)]
struct PendingReplyQueues {
    by_peer: HashMap<ConnectionId, VecDeque<PendingReply>>,
    ready: VecDeque<ConnectionId>,
    len: usize,
}

impl PendingReplyQueues {
    fn len(&self) -> usize {
        self.len
    }

    fn peer_len(&self, peer: ConnectionId) -> usize {
        self.by_peer.get(&peer).map_or(0, VecDeque::len)
    }

    fn peer_count(&self) -> usize {
        self.ready.len()
    }

    fn push(&mut self, peer: ConnectionId, reply: PendingReply) {
        let queue = self.by_peer.entry(peer).or_insert_with(|| {
            self.ready.push_back(peer);
            VecDeque::new()
        });
        queue.push_back(reply);
        self.len += 1;
    }

    fn front(&self) -> Option<PendingPeerReply> {
        let peer = *self.ready.front()?;
        let reply = *self
            .by_peer
            .get(&peer)
            .and_then(|queue| queue.front())
            .expect("ready pending-reply peer has no queued reply");
        Some(PendingPeerReply { peer, reply })
    }

    fn complete_front(&mut self, peer: ConnectionId) {
        assert_eq!(self.ready.pop_front(), Some(peer));
        let empty = {
            let queue = self
                .by_peer
                .get_mut(&peer)
                .expect("ready pending-reply peer disappeared");
            queue
                .pop_front()
                .expect("ready pending-reply peer has no queued reply");
            queue.is_empty()
        };
        self.len -= 1;
        if empty {
            self.by_peer.remove(&peer);
        } else {
            self.ready.push_back(peer);
        }
    }

    fn rotate_front(&mut self, peer: ConnectionId) {
        assert_eq!(self.ready.pop_front(), Some(peer));
        self.ready.push_back(peer);
    }

    fn remove_peer(&mut self, peer: ConnectionId) -> usize {
        let removed = self.by_peer.remove(&peer).map_or(0, |queue| queue.len());
        if removed != 0 {
            self.ready.retain(|queued| *queued != peer);
            self.len -= removed;
        }
        removed
    }

    fn clear(&mut self) {
        self.by_peer.clear();
        self.ready.clear();
        self.len = 0;
    }
}

#[derive(Default)]
struct EcsIrRuntimeState {
    session: Option<SessionIdentity>,
    catalog_source: Option<CatalogSourceIdentity>,
    catalog: Option<ScriptReplicationCatalog>,
    catalog_usable: bool,
    handshake: Option<ScriptSchemaHandshake<ConnectionId>>,
    peers: HashSet<ConnectionId>,
    offers_sent: HashSet<ConnectionId>,
    accepted_generations: HashMap<ConnectionId, SchemaGeneration>,
    pending_replies: PendingReplyQueues,
    cleanup_pending_peers: HashSet<ConnectionId>,
    last_catalog_error: Option<String>,
}

impl Resource for EcsIrRuntimeState {}

impl EcsIrRuntimeState {
    fn role(&self) -> ReplicationBridgeRole {
        self.session
            .map_or(ReplicationBridgeRole::Offline, |session| session.role)
    }

    fn ready_peers(&self) -> Vec<ConnectionId> {
        let Some(handshake) = self.handshake.as_ref() else {
            return Vec::new();
        };
        let mut peers = self
            .peers
            .iter()
            .copied()
            .filter(|peer| handshake.is_ready(*peer))
            .collect::<Vec<_>>();
        peers.sort_unstable_by_key(|peer| peer.0);
        peers
    }
}

struct RuntimeResources {
    bridge: ReplicationBridgeSession,
    runtime: EcsIrRuntimeState,
    client: EcsIrClientReplication,
    server: EcsIrServerReplication,
    status: EcsIrReplicationStatus,
}

impl RuntimeResources {
    fn take(world: &mut World) -> Option<Self> {
        let bridge = world.get_resource::<ReplicationBridgeSession>()?.clone();
        let runtime = world
            .remove_resource::<EcsIrRuntimeState>()
            .unwrap_or_default();
        let client = world
            .remove_resource::<EcsIrClientReplication>()
            .unwrap_or_default();
        let server = world
            .remove_resource::<EcsIrServerReplication>()
            .unwrap_or_default();
        let status = world
            .remove_resource::<EcsIrReplicationStatus>()
            .unwrap_or_default();
        Some(Self {
            bridge,
            runtime,
            client,
            server,
            status,
        })
    }

    fn restore(self, world: &mut World) {
        world.insert_resource(self.runtime);
        world.insert_resource(self.client);
        world.insert_resource(self.server);
        world.insert_resource(self.status);
    }
}

fn ecs_ir_apply(world: &mut World) {
    let Some(mut resources) = RuntimeResources::take(world) else {
        return;
    };
    if !synchronize_session(world, &mut resources) || !synchronize_catalog(world, &mut resources) {
        refresh_status(&mut resources);
        resources.restore(world);
        return;
    }
    reconcile_peers(world, &mut resources);
    process_inbound(world, &mut resources);
    offer_schema_to_servers(&mut resources);
    refresh_status(&mut resources);
    resources.restore(world);
}

fn ecs_ir_emit(world: &mut World) {
    let Some(mut resources) = RuntimeResources::take(world) else {
        return;
    };
    emit_server_snapshots(world, &mut resources);
    refresh_status(&mut resources);
    resources.restore(world);
}

fn synchronize_session(world: &mut World, resources: &mut RuntimeResources) -> bool {
    let bridge_status = resources.bridge.status();
    let next = SessionIdentity {
        role: bridge_status.role,
        generation: bridge_status.generation,
    };
    if resources.runtime.session == Some(next) {
        return true;
    }

    if let Err(error) = reset_protocol_state(
        world,
        &mut resources.runtime,
        &mut resources.client,
        &mut resources.server,
    ) {
        handle_protocol_reset_failure(world, resources, "session transition", error);
        return false;
    }
    resources.runtime.session = Some(next);
    resources.runtime.handshake = if next.role == ReplicationBridgeRole::Offline {
        resources.runtime.catalog_usable = false;
        None
    } else if resources.runtime.catalog_usable {
        resources
            .runtime
            .catalog
            .as_ref()
            .map(|catalog| ScriptSchemaHandshake::new(catalog.schema().clone()))
    } else {
        None
    };
    resources.status.role = next.role;
    resources.status.bridge_generation = next.generation;
    resources.status.catalog_revision = None;
    resources.status.last_error = None;
    true
}

fn synchronize_catalog(world: &mut World, resources: &mut RuntimeResources) -> bool {
    if resources.runtime.role() == ReplicationBridgeRole::Offline {
        return suspend_catalog(world, resources);
    }

    let Some(script_types) = world.get_resource::<ScriptTypeMap>() else {
        return suspend_catalog(world, resources);
    };
    if script_types.registration_set_active() {
        return suspend_catalog(world, resources);
    }
    let Some(field_map) = world.get_resource::<FieldMapResource>() else {
        return suspend_catalog(world, resources);
    };
    let source = CatalogSourceIdentity {
        field_map_instance: field_map.instance_id(),
        registration_revision: script_types.active_revision(),
    };
    if resources.runtime.catalog_source == Some(source) {
        if let Some(catalog) = resources.runtime.catalog.as_ref() {
            if resources.runtime.handshake.is_none() {
                resources.runtime.handshake =
                    Some(ScriptSchemaHandshake::new(catalog.schema().clone()));
            }
            resources.runtime.catalog_usable = true;
            resources.status.catalog_revision = resources
                .runtime
                .catalog
                .as_ref()
                .map(ScriptReplicationCatalog::registration_revision);
        } else if let Some(message) = resources.runtime.last_catalog_error.clone() {
            disconnect_all(world, resources, message);
        }
        return true;
    }
    let discovered = discover_script_replication_catalog(field_map, script_types);
    match discovered {
        Ok(catalog) => activate_catalog(world, resources, source, catalog),
        Err(error) => reject_local_catalog(world, resources, source, error),
    }
}

fn suspend_catalog(world: &mut World, resources: &mut RuntimeResources) -> bool {
    if !resources.runtime.catalog_usable {
        if let Err(error) = release_server_registry_domain(world) {
            handle_protocol_reset_failure(world, resources, "catalog suspension", error);
            return false;
        }
        resources.server.reset();
        resources.status.catalog_revision = None;
        return true;
    }
    if let Err(error) = reset_protocol_state(
        world,
        &mut resources.runtime,
        &mut resources.client,
        &mut resources.server,
    ) {
        handle_protocol_reset_failure(world, resources, "catalog suspension", error);
        return false;
    }
    resources.runtime.catalog_usable = false;
    resources.status.catalog_revision = None;
    let reset = resources.runtime.handshake.as_mut().map(|handshake| {
        let schema = handshake.schema().clone();
        handshake.reset(schema)
    });
    if let Some(Err(error)) = reset {
        resources.runtime.handshake = None;
        disconnect_all(
            world,
            resources,
            format!("schema generation reset failed: {error}"),
        );
    }
    true
}

fn activate_catalog(
    world: &mut World,
    resources: &mut RuntimeResources,
    source: CatalogSourceIdentity,
    catalog: ScriptReplicationCatalog,
) -> bool {
    let changed = resources.runtime.catalog.as_ref().is_none_or(|active| {
        active.registration_revision() != catalog.registration_revision()
            || active.schema() != catalog.schema()
    });
    if changed {
        if let Err(error) = reset_protocol_state(
            world,
            &mut resources.runtime,
            &mut resources.client,
            &mut resources.server,
        ) {
            handle_protocol_reset_failure(world, resources, "catalog activation", error);
            return false;
        }
        let next_handshake = match resources.runtime.handshake.take() {
            Some(mut handshake) => match handshake.reset(catalog.schema().clone()) {
                Ok(_) => Some(handshake),
                Err(error) => {
                    resources.runtime.catalog = None;
                    resources.runtime.catalog_usable = false;
                    disconnect_all(
                        world,
                        resources,
                        format!("schema generation reset failed: {error}"),
                    );
                    return false;
                }
            },
            None => Some(ScriptSchemaHandshake::new(catalog.schema().clone())),
        };
        resources.runtime.handshake = next_handshake;
        resources.runtime.catalog = Some(catalog);
    } else if resources.runtime.handshake.is_none() {
        resources.runtime.handshake = Some(ScriptSchemaHandshake::new(catalog.schema().clone()));
    }
    resources.runtime.catalog_source = Some(source);
    resources.runtime.catalog_usable = true;
    resources.runtime.last_catalog_error = None;
    resources.status.catalog_revision = resources
        .runtime
        .catalog
        .as_ref()
        .map(ScriptReplicationCatalog::registration_revision);
    true
}

fn reject_local_catalog(
    world: &mut World,
    resources: &mut RuntimeResources,
    source: CatalogSourceIdentity,
    error: ScriptReplicationError,
) -> bool {
    let message = format!("local script replication catalog is invalid: {error}");
    let bounded_message = truncate_error(&message);
    if resources.runtime.catalog_usable {
        if let Err(cleanup_error) = reset_protocol_state(
            world,
            &mut resources.runtime,
            &mut resources.client,
            &mut resources.server,
        ) {
            handle_protocol_reset_failure(
                world,
                resources,
                "invalid local catalog rejection",
                cleanup_error,
            );
            return false;
        }
    }
    resources.runtime.catalog = None;
    resources.runtime.catalog_source = Some(source);
    resources.runtime.catalog_usable = false;
    resources.runtime.handshake = None;
    resources.status.catalog_revision = None;
    if resources.runtime.last_catalog_error.as_deref() != Some(bounded_message.as_str()) {
        tracing::error!(target: "acacia_net::ecs_ir", "{message}");
        resources.runtime.last_catalog_error = Some(bounded_message.clone());
    }
    disconnect_all(world, resources, bounded_message);
    true
}

fn reconcile_peers(world: &mut World, resources: &mut RuntimeResources) {
    let role = resources.runtime.role();
    let mut connected = resources.bridge.peers().into_iter().collect::<HashSet<_>>();
    let mut pending_cleanup = resources
        .runtime
        .cleanup_pending_peers
        .iter()
        .copied()
        .collect::<Vec<_>>();
    pending_cleanup.sort_unstable_by_key(|peer| peer.0);
    for peer in pending_cleanup {
        if connected.contains(&peer) {
            match resources.bridge.request_disconnect(peer) {
                Ok(_) => {
                    connected.remove(&peer);
                }
                Err(error) => {
                    record_runtime_error(
                        &mut resources.status,
                        peer,
                        &format!("failed to retry terminal disconnect: {error}"),
                    );
                    continue;
                }
            }
        }
        if let Err(error) = forget_peer(world, resources, peer) {
            record_runtime_error(&mut resources.status, peer, &error);
        }
    }

    let mut current = connected
        .into_iter()
        .filter(|peer| !(role == ReplicationBridgeRole::Host && peer.0 == 0))
        .collect::<HashSet<_>>();
    current.retain(|peer| !resources.runtime.cleanup_pending_peers.contains(peer));
    let mut removed = resources
        .runtime
        .peers
        .difference(&current)
        .copied()
        .collect::<Vec<_>>();
    removed.sort_unstable_by_key(|peer| peer.0);
    for peer in removed {
        if let Err(error) = forget_peer(world, resources, peer) {
            record_terminal_error(&mut resources.status, peer, &error);
        }
    }
    resources.runtime.peers.extend(current);
}

fn forget_peer(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
) -> Result<(), String> {
    if let Err(error) = resources.client.clear_peer(world, peer) {
        remove_peer_protocol_state(resources, peer);
        resources.runtime.cleanup_pending_peers.insert(peer);
        let _ = resources.bridge.request_disconnect(peer);
        return Err(format!(
            "failed to clean ECS IR state for peer {peer:?}: {error}"
        ));
    }
    remove_peer_protocol_state(resources, peer);
    resources.runtime.cleanup_pending_peers.remove(&peer);
    Ok(())
}

fn remove_peer_protocol_state(resources: &mut RuntimeResources, peer: ConnectionId) {
    resources.runtime.peers.remove(&peer);
    resources.runtime.offers_sent.remove(&peer);
    resources.runtime.accepted_generations.remove(&peer);
    resources.runtime.pending_replies.remove_peer(peer);
    if let Some(handshake) = resources.runtime.handshake.as_mut() {
        handshake.remove_peer(peer);
    }
    resources.server.remove_peer(peer);
}

fn reset_protocol_state(
    world: &mut World,
    runtime: &mut EcsIrRuntimeState,
    client: &mut EcsIrClientReplication,
    server: &mut EcsIrServerReplication,
) -> Result<(), String> {
    let client_result = client
        .reset(world)
        .map_err(|error| format!("failed to reset ECS IR client state: {error}"));
    let registry_result = release_server_registry_domain(world);
    runtime.peers.clear();
    runtime.offers_sent.clear();
    runtime.accepted_generations.clear();
    runtime.pending_replies.clear();
    runtime.cleanup_pending_peers.clear();
    server.reset();
    client_result?;
    registry_result?;
    Ok(())
}

fn release_server_registry_domain(world: &mut World) -> Result<(), String> {
    world
        .get_resource_mut::<NetworkEntityRegistry>()
        .ok_or_else(|| "failed to release ECS IR registry domain: resource is missing".to_owned())?
        .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, std::iter::empty())
        .map_err(|error| format!("failed to release ECS IR registry domain: {error}"))
}

fn handle_protocol_reset_failure(
    world: &mut World,
    resources: &mut RuntimeResources,
    context: &str,
    error: String,
) {
    let message = format!("ECS IR {context} cleanup failed: {error}");
    record_runtime_error_without_peer(&mut resources.status, &message);
    disconnect_all(world, resources, message);
}

fn process_inbound(world: &mut World, resources: &mut RuntimeResources) {
    flush_pending_replies(world, resources);
    let batches = resources
        .bridge
        .drain_inbound(MAX_REPLICATION_BRIDGE_BATCHES);
    for batch in batches {
        if resources.runtime.role() == ReplicationBridgeRole::Host && batch.peer.0 == 0 {
            continue;
        }
        if !resources.runtime.peers.contains(&batch.peer) {
            continue;
        }
        if !resources.runtime.catalog_usable {
            terminal_disconnect(
                world,
                resources,
                batch.peer,
                "received ECS IR traffic before a committed local catalog".to_owned(),
            );
            continue;
        }
        let message = match decode_ecs_ir_message(&batch.payload) {
            Ok(message) => message,
            Err(error) => {
                terminal_disconnect(
                    world,
                    resources,
                    batch.peer,
                    format!("malformed ECS IR message: {error}"),
                );
                continue;
            }
        };
        match resources.runtime.role() {
            ReplicationBridgeRole::Client => {
                process_client_message(world, resources, batch.peer, message)
            }
            ReplicationBridgeRole::Server | ReplicationBridgeRole::Host => {
                process_server_message(world, resources, batch.peer, message)
            }
            ReplicationBridgeRole::Offline => terminal_disconnect(
                world,
                resources,
                batch.peer,
                "received ECS IR traffic while offline".to_owned(),
            ),
        }
    }
}

fn process_client_message(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    message: EcsIrMessage,
) {
    match message {
        EcsIrMessage::SchemaOffer(offer) => {
            let generation = offer.generation();
            let acceptance = resources
                .runtime
                .handshake
                .as_mut()
                .ok_or_else(|| "schema handshake is unavailable".to_owned())
                .and_then(|handshake| {
                    handshake
                        .accept_offer(peer, &offer)
                        .map_err(|error| error.to_string())
                });
            let acceptance = match acceptance {
                Ok(acceptance) => acceptance,
                Err(error) => {
                    terminal_disconnect(world, resources, peer, error);
                    return;
                }
            };
            let generation_changed = resources
                .runtime
                .accepted_generations
                .insert(peer, generation)
                .is_some_and(|previous| previous != generation);
            if generation_changed {
                if let Err(error) = resources.client.clear_peer(world, peer) {
                    terminal_disconnect(
                        world,
                        resources,
                        peer,
                        format!("failed to reset peer state for a new schema generation: {error}"),
                    );
                    return;
                }
                resources.runtime.pending_replies.remove_peer(peer);
            }
            if let Err(error) =
                send_or_retain_reply(resources, peer, PendingReply::SchemaAccept(acceptance))
            {
                terminal_disconnect(world, resources, peer, error);
            }
        }
        EcsIrMessage::Snapshot(batch) => {
            if !resources
                .runtime
                .handshake
                .as_ref()
                .is_some_and(|handshake| handshake.is_ready(peer))
            {
                terminal_disconnect(
                    world,
                    resources,
                    peer,
                    "snapshot arrived before schema acceptance".to_owned(),
                );
                return;
            }
            let apply = resources
                .runtime
                .catalog
                .as_ref()
                .ok_or_else(|| "script replication catalog is unavailable".to_owned())
                .and_then(|catalog| {
                    resources
                        .client
                        .apply_snapshot(world, peer, catalog, &batch)
                        .map_err(|error| error.to_string())
                });
            match apply {
                Ok(ack) => {
                    if let Err(error) =
                        send_or_retain_reply(resources, peer, PendingReply::Ack(ack))
                    {
                        terminal_disconnect(world, resources, peer, error);
                    }
                }
                Err(error) => terminal_disconnect(world, resources, peer, error),
            }
        }
        EcsIrMessage::SchemaAccept(_) | EcsIrMessage::Ack(_) => terminal_disconnect(
            world,
            resources,
            peer,
            "client received a server-incompatible ECS IR message".to_owned(),
        ),
    }
}

fn process_server_message(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    message: EcsIrMessage,
) {
    match message {
        EcsIrMessage::SchemaAccept(acceptance) => {
            let result = resources
                .runtime
                .handshake
                .as_mut()
                .ok_or_else(|| "schema handshake is unavailable".to_owned())
                .and_then(|handshake| {
                    handshake
                        .complete_acceptance(peer, acceptance)
                        .map_err(|error| error.to_string())
                });
            if let Err(error) = result {
                terminal_disconnect(world, resources, peer, error);
            }
        }
        EcsIrMessage::Ack(ack) => {
            if !resources
                .runtime
                .handshake
                .as_ref()
                .is_some_and(|handshake| handshake.is_ready(peer))
            {
                terminal_disconnect(
                    world,
                    resources,
                    peer,
                    "acknowledgement arrived before schema acceptance".to_owned(),
                );
                return;
            }
            if let Err(error) = resources.server.acknowledge(peer, ack.sequence()) {
                terminal_disconnect(world, resources, peer, error.to_string());
            }
        }
        EcsIrMessage::SchemaOffer(_) | EcsIrMessage::Snapshot(_) => terminal_disconnect(
            world,
            resources,
            peer,
            "server received a client-incompatible ECS IR message".to_owned(),
        ),
    }
}

fn offer_schema_to_servers(resources: &mut RuntimeResources) {
    if !matches!(
        resources.runtime.role(),
        ReplicationBridgeRole::Server | ReplicationBridgeRole::Host
    ) || !resources.runtime.catalog_usable
    {
        return;
    }
    let mut peers = resources.runtime.peers.iter().copied().collect::<Vec<_>>();
    peers.sort_unstable_by_key(|peer| peer.0);
    for peer in peers {
        if resources
            .runtime
            .handshake
            .as_ref()
            .is_some_and(|handshake| handshake.is_ready(peer))
            || resources.runtime.offers_sent.contains(&peer)
        {
            continue;
        }
        let offer = resources
            .runtime
            .handshake
            .as_mut()
            .ok_or_else(|| "schema handshake is unavailable".to_owned())
            .and_then(|handshake| {
                handshake
                    .offer_for_peer(peer)
                    .map_err(|error| error.to_string())
            });
        let offer = match offer {
            Ok(offer) => offer,
            Err(error) => {
                terminal_disconnect_without_world(resources, peer, error);
                continue;
            }
        };
        match enqueue_message(&resources.bridge, peer, &EcsIrMessage::SchemaOffer(offer)) {
            Ok(()) => {
                resources.runtime.offers_sent.insert(peer);
            }
            Err(error) if error.is_global_backpressure() => {}
            Err(error) => {
                terminal_disconnect_without_world(resources, peer, error.to_string());
            }
        }
    }
}

fn emit_server_snapshots(world: &mut World, resources: &mut RuntimeResources) {
    if !matches!(
        resources.runtime.role(),
        ReplicationBridgeRole::Server | ReplicationBridgeRole::Host
    ) {
        if let Some(journal) = world.get_resource_mut::<ScriptMutationJournal>() {
            journal.clear();
        }
        return;
    }
    if !resources.runtime.catalog_usable {
        return;
    }
    let ready = resources.runtime.ready_peers();
    let mutations = world.resource::<ScriptMutationJournal>().read();
    let result = resources
        .runtime
        .catalog
        .as_ref()
        .ok_or(EcsIrRuntimeEmitError::CatalogUnavailable)
        .and_then(|catalog| {
            resources
                .server
                .emit(world, catalog, &ready, &resources.bridge, &mutations)
                .map_err(EcsIrRuntimeEmitError::Server)
        });
    match result {
        Ok(emission) => handle_server_emission(world, resources, &emission),
        Err(error) => {
            let message = error.to_string();
            if ready.is_empty() {
                record_runtime_error_without_peer(&mut resources.status, &message);
            } else {
                for peer in ready {
                    terminal_disconnect(world, resources, peer, message.clone());
                }
            }
        }
    }
}

fn handle_server_emission(
    world: &mut World,
    resources: &mut RuntimeResources,
    emission: &EcsIrServerEmission,
) {
    for failure in emission.terminal_failures() {
        disconnect_server_peer_failure(world, resources, failure.peer(), failure.error());
    }
    if emission.journal_covered() {
        world.resource_mut::<ScriptMutationJournal>().clear();
    }
}

fn disconnect_server_peer_failure(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    error: &EcsIrServerError,
) {
    terminal_disconnect(world, resources, peer, error.to_string());
}

#[derive(Debug, thiserror::Error)]
enum EcsIrRuntimeEmitError {
    #[error("script replication catalog is unavailable")]
    CatalogUnavailable,
    #[error(transparent)]
    Server(#[from] EcsIrServerError),
}

#[derive(Debug, thiserror::Error)]
enum EcsIrEnqueueError {
    #[error(transparent)]
    Wire(#[from] EcsIrWireError),
    #[error(transparent)]
    Bridge(#[from] ReplicationBridgeError),
}

impl EcsIrEnqueueError {
    fn is_global_backpressure(&self) -> bool {
        matches!(
            self,
            Self::Bridge(
                ReplicationBridgeError::QueueCapacity | ReplicationBridgeError::ByteCapacity
            )
        )
    }
}

fn enqueue_message(
    bridge: &ReplicationBridgeSession,
    peer: ConnectionId,
    message: &EcsIrMessage,
) -> Result<(), EcsIrEnqueueError> {
    let payload = encode_ecs_ir_message(message)?;
    bridge.enqueue_outbound(peer, payload)?;
    Ok(())
}

fn send_or_retain_reply(
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    reply: PendingReply,
) -> Result<(), String> {
    if resources.runtime.pending_replies.peer_len(peer) != 0 {
        return retain_reply(&mut resources.runtime, peer, reply);
    }
    match enqueue_message(&resources.bridge, peer, &reply.into_message()) {
        Ok(()) => Ok(()),
        Err(error) if error.is_global_backpressure() => {
            retain_reply(&mut resources.runtime, peer, reply)
        }
        Err(error) => Err(error.to_string()),
    }
}

fn retain_reply(
    runtime: &mut EcsIrRuntimeState,
    peer: ConnectionId,
    reply: PendingReply,
) -> Result<(), String> {
    if runtime.pending_replies.len() >= MAX_PENDING_ECS_IR_REPLIES {
        return Err(format!(
            "pending ECS IR reply limit {MAX_PENDING_ECS_IR_REPLIES} exceeded"
        ));
    }
    if runtime.pending_replies.peer_len(peer) >= MAX_PENDING_ECS_IR_REPLIES_PER_PEER {
        return Err(format!(
            "pending ECS IR reply limit {MAX_PENDING_ECS_IR_REPLIES_PER_PEER} exceeded for peer {peer:?}"
        ));
    }
    runtime.pending_replies.push(peer, reply);
    Ok(())
}

fn flush_pending_replies(world: &mut World, resources: &mut RuntimeResources) {
    loop {
        let peers_this_round = resources.runtime.pending_replies.peer_count();
        if peers_this_round == 0 {
            return;
        }
        let mut progressed = false;
        for _ in 0..peers_this_round {
            let pending = resources
                .runtime
                .pending_replies
                .front()
                .expect("pending-reply round lost its ready peer");
            if !resources.runtime.peers.contains(&pending.peer) {
                resources.runtime.pending_replies.remove_peer(pending.peer);
                progressed = true;
                continue;
            }
            match enqueue_message(
                &resources.bridge,
                pending.peer,
                &pending.reply.into_message(),
            ) {
                Ok(()) => {
                    resources
                        .runtime
                        .pending_replies
                        .complete_front(pending.peer);
                    progressed = true;
                }
                Err(error) if error.is_global_backpressure() => {
                    resources.runtime.pending_replies.rotate_front(pending.peer);
                }
                Err(error) => {
                    terminal_disconnect(world, resources, pending.peer, error.to_string());
                    progressed = true;
                }
            }
        }
        if !progressed {
            return;
        }
    }
}

fn terminal_disconnect(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    message: String,
) {
    let disconnect_error = resources
        .bridge
        .request_disconnect(peer)
        .err()
        .filter(|error| *error != ReplicationBridgeError::UnknownPeer);
    let mut message = match forget_peer(world, resources, peer) {
        Ok(()) => message,
        Err(cleanup_error) => format!("{message}; {cleanup_error}"),
    };
    if let Some(error) = disconnect_error {
        message.push_str(&format!("; failed to request terminal disconnect: {error}"));
    }
    if resources.bridge.peers().contains(&peer) {
        resources.runtime.cleanup_pending_peers.insert(peer);
    }
    record_terminal_error(&mut resources.status, peer, &message);
}

fn terminal_disconnect_without_world(
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    message: String,
) {
    let disconnect_error = resources
        .bridge
        .request_disconnect(peer)
        .err()
        .filter(|error| *error != ReplicationBridgeError::UnknownPeer);
    resources.runtime.peers.remove(&peer);
    resources.runtime.offers_sent.remove(&peer);
    resources.runtime.accepted_generations.remove(&peer);
    resources.runtime.pending_replies.remove_peer(peer);
    if resources.bridge.peers().contains(&peer) {
        resources.runtime.cleanup_pending_peers.insert(peer);
    } else {
        resources.runtime.cleanup_pending_peers.remove(&peer);
    }
    if let Some(handshake) = resources.runtime.handshake.as_mut() {
        handshake.remove_peer(peer);
    }
    resources.server.remove_peer(peer);
    debug_assert_ne!(resources.runtime.role(), ReplicationBridgeRole::Client);
    let message = match disconnect_error {
        Some(error) => format!("{message}; failed to request terminal disconnect: {error}"),
        None => message,
    };
    record_terminal_error(&mut resources.status, peer, &message);
}

fn disconnect_all(world: &mut World, resources: &mut RuntimeResources, message: String) {
    let role = resources.runtime.role();
    let mut peers = resources.runtime.peers.iter().copied().collect::<Vec<_>>();
    peers.extend(
        resources
            .bridge
            .peers()
            .into_iter()
            .filter(|peer| !(role == ReplicationBridgeRole::Host && peer.0 == 0)),
    );
    peers.extend(resources.runtime.cleanup_pending_peers.iter().copied());
    peers.sort_unstable_by_key(|peer| peer.0);
    peers.dedup();
    for peer in peers {
        terminal_disconnect(world, resources, peer, message.clone());
    }
}

fn record_terminal_error(status: &mut EcsIrReplicationStatus, peer: ConnectionId, message: &str) {
    tracing::warn!(target: "acacia_net::ecs_ir", ?peer, "{message}");
    status.terminal_disconnects = status.terminal_disconnects.saturating_add(1);
    status.last_error = Some(truncate_error(message));
}

fn record_runtime_error(status: &mut EcsIrReplicationStatus, peer: ConnectionId, message: &str) {
    tracing::warn!(target: "acacia_net::ecs_ir", ?peer, "{message}");
    status.last_error = Some(truncate_error(message));
}

fn record_runtime_error_without_peer(status: &mut EcsIrReplicationStatus, message: &str) {
    tracing::error!(target: "acacia_net::ecs_ir", "{message}");
    status.last_error = Some(truncate_error(message));
}

fn truncate_error(message: &str) -> String {
    if message.len() <= MAX_ECS_IR_RUNTIME_ERROR_BYTES {
        return message.to_owned();
    }
    let mut end = MAX_ECS_IR_RUNTIME_ERROR_BYTES;
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    message[..end].to_owned()
}

fn refresh_status(resources: &mut RuntimeResources) {
    let bridge = resources.bridge.status();
    resources.status.role = bridge.role;
    resources.status.bridge_generation = bridge.generation;
    resources.status.connected_peers = resources.runtime.peers.len();
    resources.status.ready_peers = resources.runtime.ready_peers().len();
    resources.status.catalog_revision = resources
        .runtime
        .catalog
        .as_ref()
        .filter(|_| resources.runtime.catalog_usable)
        .map(ScriptReplicationCatalog::registration_revision);
}

#[cfg(test)]
mod tests {
    use super::super::bridge::{
        MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER, MAX_REPLICATION_BRIDGE_DISCONNECT_REQUESTS,
    };
    use super::super::schema::ScriptReplicationSchema;
    use super::*;

    fn empty_metadata_app(role: ReplicationBridgeRole) -> App {
        let mut app = App::new();
        app.add_plugin(EcsIrReplicationPlugin);
        app.add_resource(FieldMapResource::new());
        app.add_resource(ScriptTypeMap::new());
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        bridge.transition(role, 1).unwrap();
        bridge.connect_peer(ConnectionId(7)).unwrap();
        app
    }

    fn saturate_global_outbound(bridge: &ReplicationBridgeSession) {
        let peer_count = MAX_REPLICATION_BRIDGE_BATCHES / MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER;
        assert_eq!(
            peer_count * MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER,
            MAX_REPLICATION_BRIDGE_BATCHES
        );
        for offset in 0..peer_count {
            let peer = ConnectionId(100 + offset as u64);
            bridge.connect_peer(peer).unwrap();
            for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
                bridge.enqueue_outbound(peer, vec![0]).unwrap();
            }
        }
    }

    #[test]
    fn runtime_plugin_is_idempotent_and_inert_without_script_metadata() {
        let mut app = App::new();
        app.add_plugin(EcsIrReplicationPlugin);
        app.add_plugin(EcsIrReplicationPlugin);

        assert!(app
            .world
            .get_resource::<ReplicationBridgeSession>()
            .is_some());
        assert!(app.world.get_resource::<NetworkEntityMappings>().is_some());
        assert!(app.world.get_resource::<NetworkEntityRegistry>().is_some());
        assert!(!app
            .world
            .resource::<EcsIrReplicationStatus>()
            .catalog_ready());
    }

    #[test]
    fn bounded_error_snapshot_preserves_utf8_boundaries() {
        let message = "界".repeat(MAX_ECS_IR_RUNTIME_ERROR_BYTES);
        let truncated = truncate_error(&message);
        assert!(truncated.len() <= MAX_ECS_IR_RUNTIME_ERROR_BYTES);
        assert!(truncated.is_char_boundary(truncated.len()));
    }

    #[test]
    fn protocol_reset_releases_only_the_authoritative_ecs_ir_registry_domain() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        let entity = app.world.spawn();
        let registry = app.world.resource_mut::<NetworkEntityRegistry>();
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [entity])
            .unwrap();
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [entity])
            .unwrap();
        let stable_id = registry.id_for(entity).unwrap();
        let mut resources = RuntimeResources::take(&mut app.world).unwrap();

        reset_protocol_state(
            &mut app.world,
            &mut resources.runtime,
            &mut resources.client,
            &mut resources.server,
        )
        .unwrap();

        let registry = app.world.resource::<NetworkEntityRegistry>();
        assert_eq!(registry.id_for(entity), Some(stable_id));
        assert!(registry.domain_contains(NetworkEntityRegistryDomain::Components, entity));
        assert!(!registry.domain_contains(NetworkEntityRegistryDomain::EcsIr, entity));
        resources.restore(&mut app.world);
    }

    #[test]
    fn zero_ready_runtime_reconciles_registry_before_clearing_mutation_journal() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        ecs_ir_apply(&mut app.world);
        assert!(app
            .world
            .resource::<EcsIrRuntimeState>()
            .ready_peers()
            .is_empty());
        let entity = app.world.spawn();
        app.world
            .resource_mut::<NetworkEntityRegistry>()
            .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [entity])
            .unwrap();
        app.world
            .resource_mut::<ScriptMutationJournal>()
            .force_full_resync();

        ecs_ir_emit(&mut app.world);

        assert!(!app
            .world
            .resource::<NetworkEntityRegistry>()
            .domain_contains(NetworkEntityRegistryDomain::EcsIr, entity));
        assert!(app.world.resource::<ScriptMutationJournal>().is_empty());
    }

    #[test]
    fn host_excludes_the_local_zero_peer_from_runtime_state() {
        let mut app = App::new();
        app.add_plugin(EcsIrReplicationPlugin);
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        bridge.transition(ReplicationBridgeRole::Host, 1).unwrap();
        bridge.connect_peer(ConnectionId(0)).unwrap();

        ecs_ir_apply(&mut app.world);

        let status = app.world.resource::<EcsIrReplicationStatus>();
        assert_eq!(status.role(), ReplicationBridgeRole::Host);
        assert_eq!(status.connected_peers(), 0);
    }

    #[test]
    fn server_handshake_becomes_ready_only_after_the_exact_acceptance() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        ecs_ir_apply(&mut app.world);

        let bridge = app.world.resource::<ReplicationBridgeSession>();
        let length = bridge.next_outbound_len().unwrap().unwrap();
        let mut payload = vec![0_u8; length];
        let lease = bridge.lease_outbound_into(&mut payload).unwrap().unwrap();
        bridge.complete_outbound(lease.id, true).unwrap();
        let EcsIrMessage::SchemaOffer(offer) = decode_ecs_ir_message(&payload).unwrap() else {
            panic!("server did not emit a schema offer");
        };
        let acceptance = ScriptSchemaAccept::new(offer.generation(), offer.digest());
        let payload = encode_ecs_ir_message(&EcsIrMessage::SchemaAccept(acceptance)).unwrap();
        bridge.push_inbound(ConnectionId(7), &payload).unwrap();

        ecs_ir_apply(&mut app.world);

        let status = app.world.resource::<EcsIrReplicationStatus>();
        assert_eq!(status.connected_peers(), 1);
        assert_eq!(status.ready_peers(), 1);
        assert_eq!(status.terminal_disconnects(), 0);
    }

    #[test]
    fn wrong_role_message_requests_terminal_disconnect() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Client);
        ecs_ir_apply(&mut app.world);
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        let ack = EcsIrAck::new(std::num::NonZeroU64::MIN);
        let payload = encode_ecs_ir_message(&EcsIrMessage::Ack(ack)).unwrap();
        bridge.push_inbound(ConnectionId(7), &payload).unwrap();

        ecs_ir_apply(&mut app.world);

        let bridge = app.world.resource::<ReplicationBridgeSession>();
        let lease = bridge
            .lease_disconnect_request()
            .unwrap()
            .expect("terminal disconnect was not retained");
        assert_eq!(lease.peer, ConnectionId(7));
        bridge.complete_disconnect_request(lease.id, true).unwrap();
        let status = app.world.resource::<EcsIrReplicationStatus>();
        assert_eq!(status.connected_peers(), 0);
        assert_eq!(status.terminal_disconnects(), 1);
    }

    #[test]
    fn schema_offer_global_backpressure_retries_without_disconnect() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        saturate_global_outbound(bridge);

        ecs_ir_apply(&mut app.world);

        let runtime = app.world.resource::<EcsIrRuntimeState>();
        assert!(!runtime.offers_sent.contains(&ConnectionId(7)));
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        assert!(bridge.lease_disconnect_request().unwrap().is_none());
        let mut payload = [0_u8; 1];
        let lease = bridge.lease_outbound_into(&mut payload).unwrap().unwrap();
        bridge.complete_outbound(lease.id, true).unwrap();

        ecs_ir_apply(&mut app.world);

        assert!(app
            .world
            .resource::<EcsIrRuntimeState>()
            .offers_sent
            .contains(&ConnectionId(7)));
    }

    #[test]
    fn schema_offer_peer_backpressure_disconnects_only_the_offender() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        let offender = ConnectionId(7);
        let healthy = ConnectionId(8);
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        bridge.connect_peer(healthy).unwrap();
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
            bridge.enqueue_outbound(offender, vec![0]).unwrap();
        }

        ecs_ir_apply(&mut app.world);

        let runtime = app.world.resource::<EcsIrRuntimeState>();
        assert_eq!(runtime.peers, HashSet::from([healthy]));
        assert!(runtime.offers_sent.contains(&healthy));
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        assert_eq!(bridge.peers(), vec![healthy]);
        let disconnect = bridge.lease_disconnect_request().unwrap().unwrap();
        assert_eq!(disconnect.peer, offender);
        assert_eq!(
            app.world
                .resource::<EcsIrReplicationStatus>()
                .terminal_disconnects(),
            1
        );
    }

    #[test]
    fn schema_accept_global_backpressure_is_bounded_and_retried() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Client);
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        saturate_global_outbound(bridge);
        let mut resources = RuntimeResources::take(&mut app.world).unwrap();
        resources.runtime.session = Some(SessionIdentity {
            role: ReplicationBridgeRole::Client,
            generation: 1,
        });
        resources.runtime.peers.insert(ConnectionId(7));
        let schema = ScriptReplicationSchema::try_new(
            Vec::new(),
            acacia_scripting_core::ReferenceSchemaDigest::new(1),
        )
        .unwrap();
        let acceptance = ScriptSchemaAccept::new(SchemaGeneration::INITIAL, schema.digest());

        send_or_retain_reply(
            &mut resources,
            ConnectionId(7),
            PendingReply::SchemaAccept(acceptance),
        )
        .unwrap();

        assert_eq!(resources.runtime.pending_replies.len(), 1);
        assert!(resources
            .bridge
            .lease_disconnect_request()
            .unwrap()
            .is_none());
        let mut payload = [0_u8; 1];
        let lease = resources
            .bridge
            .lease_outbound_into(&mut payload)
            .unwrap()
            .unwrap();
        resources.bridge.complete_outbound(lease.id, true).unwrap();
        flush_pending_replies(&mut app.world, &mut resources);
        assert_eq!(resources.runtime.pending_replies.len(), 0);
        resources.restore(&mut app.world);
    }

    #[test]
    fn failed_peer_cleanup_is_quarantined_and_retried() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Client);
        let mut resources = RuntimeResources::take(&mut app.world).unwrap();
        let peer = ConnectionId(7);
        resources.runtime.peers.insert(peer);
        let mappings = app
            .world
            .remove_resource::<NetworkEntityMappings>()
            .unwrap();

        let error = forget_peer(&mut app.world, &mut resources, peer).unwrap_err();

        assert!(error.contains("requires NetworkEntityMappings"));
        assert!(!resources.runtime.peers.contains(&peer));
        assert!(resources.runtime.cleanup_pending_peers.contains(&peer));

        app.world.insert_resource(mappings);
        forget_peer(&mut app.world, &mut resources, peer).unwrap();
        assert!(!resources.runtime.cleanup_pending_peers.contains(&peer));
        resources.restore(&mut app.world);
    }

    #[test]
    fn aggregate_baseline_failure_disconnects_only_its_peer() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        let healthy = ConnectionId(8);
        app.world
            .resource::<ReplicationBridgeSession>()
            .connect_peer(healthy)
            .unwrap();
        let mut resources = RuntimeResources::take(&mut app.world).unwrap();
        let offender = ConnectionId(7);
        resources.runtime.peers.extend([offender, healthy]);
        let error = EcsIrServerError::AggregatePeerEntityBaselineLimit {
            peer: offender,
            projected: 2,
            limit: 1,
        };

        disconnect_server_peer_failure(&mut app.world, &mut resources, offender, &error);

        assert_eq!(resources.runtime.peers, HashSet::from([healthy]));
        assert_eq!(resources.bridge.peers(), vec![healthy]);
        let disconnect = resources
            .bridge
            .lease_disconnect_request()
            .unwrap()
            .unwrap();
        assert_eq!(disconnect.peer, offender);
        resources.restore(&mut app.world);
    }

    #[test]
    fn terminal_snapshot_peer_failure_disconnects_only_its_peer() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        let healthy = ConnectionId(8);
        app.world
            .resource::<ReplicationBridgeSession>()
            .connect_peer(healthy)
            .unwrap();
        let mut resources = RuntimeResources::take(&mut app.world).unwrap();
        let offender = ConnectionId(7);
        resources.runtime.peers.extend([offender, healthy]);
        let error = EcsIrServerError::PeerBridge {
            peer: offender,
            source: ReplicationBridgeError::DisconnectPending,
        };

        disconnect_server_peer_failure(&mut app.world, &mut resources, offender, &error);

        assert_eq!(resources.runtime.peers, HashSet::from([healthy]));
        assert_eq!(resources.bridge.peers(), vec![healthy]);
        let disconnect = resources
            .bridge
            .lease_disconnect_request()
            .unwrap()
            .unwrap();
        assert_eq!(disconnect.peer, offender);
        resources.restore(&mut app.world);
    }

    #[test]
    fn global_snapshot_backpressure_still_processes_prior_terminal_failures() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        let offender = ConnectionId(7);
        let healthy = ConnectionId(8);
        app.world
            .resource::<ReplicationBridgeSession>()
            .connect_peer(healthy)
            .unwrap();
        app.world
            .resource_mut::<ScriptMutationJournal>()
            .force_full_resync();
        let mut resources = RuntimeResources::take(&mut app.world).unwrap();
        resources.runtime.peers.extend([offender, healthy]);
        let emission = EcsIrServerEmission::backpressured_failure_for_test(
            vec![offender, healthy],
            offender,
            EcsIrServerError::SequenceExhausted,
            ReplicationBridgeError::QueueCapacity,
        );

        handle_server_emission(&mut app.world, &mut resources, &emission);

        assert!(!resources.runtime.peers.contains(&offender));
        assert!(resources.runtime.peers.contains(&healthy));
        assert_eq!(resources.bridge.peers(), vec![healthy]);
        assert!(!app.world.resource::<ScriptMutationJournal>().is_empty());
        let disconnect = resources
            .bridge
            .lease_disconnect_request()
            .unwrap()
            .unwrap();
        assert_eq!(disconnect.peer, offender);
        resources.restore(&mut app.world);
    }

    #[test]
    fn exhausted_disconnect_queue_quarantines_then_retries_terminal_peer() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        let offender = ConnectionId(7);
        let mut resources = RuntimeResources::take(&mut app.world).unwrap();
        resources.runtime.peers.insert(offender);
        for offset in 0..MAX_REPLICATION_BRIDGE_DISCONNECT_REQUESTS {
            let peer = ConnectionId(100 + offset as u64);
            resources.bridge.connect_peer(peer).unwrap();
            resources.bridge.request_disconnect(peer).unwrap();
        }

        terminal_disconnect(
            &mut app.world,
            &mut resources,
            offender,
            "terminal snapshot failure".to_owned(),
        );

        assert!(!resources.runtime.peers.contains(&offender));
        assert!(resources.runtime.cleanup_pending_peers.contains(&offender));
        assert!(resources.bridge.peers().contains(&offender));

        let completed = resources
            .bridge
            .lease_disconnect_request()
            .unwrap()
            .unwrap();
        resources
            .bridge
            .complete_disconnect_request(completed.id, true)
            .unwrap();
        reconcile_peers(&mut app.world, &mut resources);

        assert!(!resources.runtime.cleanup_pending_peers.contains(&offender));
        assert!(!resources.bridge.peers().contains(&offender));
        resources.restore(&mut app.world);
    }

    #[test]
    fn pending_reply_peer_backpressure_disconnects_only_the_offender() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        let blocked = ConnectionId(7);
        let healthy = ConnectionId(8);
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        bridge.connect_peer(healthy).unwrap();
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
            bridge.enqueue_outbound(blocked, vec![0]).unwrap();
        }

        let mut resources = RuntimeResources::take(&mut app.world).unwrap();
        resources.runtime.session = Some(SessionIdentity {
            role: ReplicationBridgeRole::Server,
            generation: 1,
        });
        resources.runtime.peers.extend([blocked, healthy]);
        let first = EcsIrAck::new(std::num::NonZeroU64::MIN);
        let second = EcsIrAck::new(std::num::NonZeroU64::new(2).unwrap());
        retain_reply(&mut resources.runtime, blocked, PendingReply::Ack(first)).unwrap();
        retain_reply(&mut resources.runtime, blocked, PendingReply::Ack(second)).unwrap();
        retain_reply(&mut resources.runtime, healthy, PendingReply::Ack(first)).unwrap();

        flush_pending_replies(&mut app.world, &mut resources);

        assert_eq!(resources.runtime.pending_replies.len(), 0);
        assert_eq!(resources.runtime.pending_replies.peer_len(blocked), 0);
        assert_eq!(resources.runtime.pending_replies.peer_len(healthy), 0);
        assert_eq!(resources.runtime.peers, HashSet::from([healthy]));
        assert_eq!(resources.bridge.status().outbound_batches, 1);
        let disconnect = resources
            .bridge
            .lease_disconnect_request()
            .unwrap()
            .unwrap();
        assert_eq!(disconnect.peer, blocked);
        assert_eq!(resources.status.terminal_disconnects(), 1);
        resources.restore(&mut app.world);
    }

    #[test]
    fn pending_reply_per_peer_limit_preserves_capacity_for_other_peers() {
        let mut app = empty_metadata_app(ReplicationBridgeRole::Server);
        let mut resources = RuntimeResources::take(&mut app.world).unwrap();
        let blocked = ConnectionId(7);
        let healthy = ConnectionId(8);
        let ack = PendingReply::Ack(EcsIrAck::new(std::num::NonZeroU64::MIN));
        for _ in 0..MAX_PENDING_ECS_IR_REPLIES_PER_PEER {
            retain_reply(&mut resources.runtime, blocked, ack).unwrap();
        }

        let error = retain_reply(&mut resources.runtime, blocked, ack).unwrap_err();
        assert!(error.contains("for peer"));
        retain_reply(&mut resources.runtime, healthy, ack).unwrap();
        assert_eq!(
            resources.runtime.pending_replies.len(),
            MAX_PENDING_ECS_IR_REPLIES_PER_PEER + 1
        );
        resources.restore(&mut app.world);
    }
}
