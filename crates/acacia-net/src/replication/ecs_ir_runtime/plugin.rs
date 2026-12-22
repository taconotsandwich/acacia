use acacia_app::{App, Plugin};
use acacia_core::Resource;
use acacia_ecs::{Phase, World};
use acacia_script_time::schedule_sets::{NATIVE_SCRIPTS_DECLARED_LATE_SET, NATIVE_SCRIPTS_LATE_UPDATE_SET};
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use {
    acacia_script_fields::{PendingScriptFields, ScriptReferenceTable},
    acacia_scripting_core::{ManagedScriptStore, ScriptMutationJournal},
};

use super::super::bridge::ReplicationBridgeSession;
use super::super::ecs_ir_client::EcsIrClientReplication;
use super::super::ecs_ir_server::EcsIrServerReplication;
use super::super::entity::{NetworkEntityMappings, NetworkEntityRegistry};
use super::disconnect::refresh_status;
use super::emit::{emit_server_snapshots, offer_schema_to_servers};
use super::lifecycle::{synchronize_catalog, synchronize_session};
use super::peers::reconcile_peers;
use super::receive::process_inbound;
use super::state::{EcsIrRuntimeState, RuntimeResources};
use super::status::EcsIrReplicationStatus;
use super::{ECS_IR_APPLY_SET, ECS_IR_EMIT_SET};
use crate::authority::NET_VALIDATE_SET;

#[derive(Default)]
pub struct EcsIrReplicationPlugin;

impl Plugin for EcsIrReplicationPlugin {
    fn build(&self, app: &mut App) {
        ensure_resource(app, ReplicationBridgeSession::new);
        ensure_resource(app, NetworkEntityMappings::new);
        ensure_resource(app, NetworkEntityRegistry::new);
        ensure_resource(app, super::super::NetworkScriptCommands::default);
        ensure_resource(app, crate::rpc::ScriptRpcInbox::default);
        ensure_resource(app, crate::rpc::entity_send::ScriptRpcOutbox::default);
        ensure_resource(app, EcsIrClientReplication::default);
        ensure_resource(app, EcsIrServerReplication::new);
        ensure_resource(app, ManagedScriptStore::new);
        ensure_resource(app, ScriptStorageEpoch::default);
        ensure_resource(app, ScriptMutationJournal::default);
        ensure_resource(app, EcsIrRuntimeState::default);
        ensure_resource(app, EcsIrReplicationStatus::default);
        ensure_resource(app, crate::replication::NetworkClock::default);
        ensure_resource(app, crate::replication::ScriptInputProgress::default);
        ensure_resource(app, crate::rpc::prediction::ScriptPrediction::default);
        ensure_resource(app, super::super::script_interpolation::ScriptInterpolation::default);
        ensure_resource(app, crate::interpolation::InterpolationConfig::default);

        PendingScriptFields::register(&mut app.world);
        ScriptReferenceTable::register(&mut app.world);
        app.world
            .register_component::<crate::authority::NetworkOwner>("NetworkOwner");

        if app.world.get_resource::<EcsIrRuntimeInstalled>().is_some() {
            return;
        }
        app.add_resource(EcsIrRuntimeInstalled);
        super::super::native_transport::install(app);
        for consumer in ["net_drain", "script_network_pump", ECS_IR_APPLY_SET] {
            app.schedule
                .configure_set_order(Phase::EarlyUpdate, acacia_script_time::time::SCRIPT_TIME_SET, consumer);
        }
        app.add_exclusive_system_to_set(Phase::EarlyUpdate, ECS_IR_APPLY_SET, ecs_ir_apply);
        app.add_exclusive_system_to_set(Phase::LateUpdate, ECS_IR_EMIT_SET, ecs_ir_emit);
        app.schedule
            .configure_set_order(Phase::EarlyUpdate, "net_drain", ECS_IR_APPLY_SET);
        app.schedule
            .configure_set_order(Phase::EarlyUpdate, "script_network_pump", ECS_IR_APPLY_SET);
        // What a Rust script writes in its late update is validated, then sent, in the same frame.
        // An edge to a set that nothing installed is dropped, so the emission, which runs without
        // validation too, needs an edge of its own.
        for scripts in [NATIVE_SCRIPTS_LATE_UPDATE_SET, NATIVE_SCRIPTS_DECLARED_LATE_SET] {
            for consumer in [NET_VALIDATE_SET, ECS_IR_EMIT_SET] {
                app.schedule.configure_set_order(Phase::LateUpdate, scripts, consumer);
            }
        }
        app.schedule
            .configure_set_order(Phase::LateUpdate, NET_VALIDATE_SET, ECS_IR_EMIT_SET);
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

pub(super) fn ecs_ir_apply(world: &mut World) {
    let Some(mut resources) = RuntimeResources::take(world) else {
        return;
    };
    let session_ready = synchronize_session(world, &mut resources);
    let generation = resources.bridge.status().generation;
    if let Some(inbox) = world.get_resource_mut::<crate::rpc::ScriptRpcInbox>() {
        inbox.synchronize(generation, &resources.bridge.peers());
    }
    if let Some(outbox) = world.get_resource_mut::<crate::rpc::entity_send::ScriptRpcOutbox>() {
        outbox.synchronize(generation);
    }
    if !session_ready || !synchronize_catalog(world, &mut resources) {
        refresh_status(&mut resources);
        resources.restore(world);
        return;
    }
    reconcile_peers(world, &mut resources);
    super::clock::synchronize(world, &resources);
    process_inbound(world, &mut resources);
    offer_schema_to_servers(&mut resources);
    refresh_status(&mut resources);
    resources.restore(world);
    crate::rpc::dispatch::dispatch_script_rpcs(world);
    crate::rpc::prediction::run(world);
    super::super::script_interpolation::run(world);
}

pub(super) fn ecs_ir_emit(world: &mut World) {
    crate::rpc::prediction::run(world);
    let Some(mut resources) = RuntimeResources::take(world) else {
        return;
    };
    emit_server_snapshots(world, &mut resources);
    super::emit::flush_pending_replies(world, &mut resources);
    super::readiness::advance_readiness(world, &mut resources);
    super::clock::poll(world, &resources);
    refresh_status(&mut resources);
    resources.restore(world);
    crate::rpc::entity_send::flush_script_rpcs(world);
}
