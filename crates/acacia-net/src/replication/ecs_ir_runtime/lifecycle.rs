use acacia_ecs::World;
use acacia_scripting_core::ScriptTypeMap;

use super::super::bridge::ReplicationBridgeRole;
use super::super::ecs_ir_client::EcsIrClientReplication;
use super::super::ecs_ir_server::EcsIrServerReplication;
use super::super::entity::{NetworkEntityRegistry, NetworkEntityRegistryDomain};
use super::super::schema::ScriptSchemaHandshake;
use super::super::script::{
    ScriptReplicationCatalog, ScriptReplicationError, discover_world_script_replication_catalog,
    script_field_map_identity, script_registration_revision,
};
use super::disconnect::disconnect_all;
use super::state::{CatalogSourceIdentity, EcsIrRuntimeState, RuntimeResources, SessionIdentity};
use super::status::{record_runtime_error_without_peer, truncate_error};

pub(super) fn synchronize_session(world: &mut World, resources: &mut RuntimeResources) -> bool {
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

pub(super) fn synchronize_catalog(world: &mut World, resources: &mut RuntimeResources) -> bool {
    if resources.runtime.role() == ReplicationBridgeRole::Offline {
        return suspend_catalog(world, resources);
    }

    if let Err(error) = crate::rpc::registration::synchronize_script_rpc_methods(world) {
        suspend_catalog(world, resources);
        disconnect_all(world, resources, error.to_string());
        return false;
    }
    let source = {
        let registering = world
            .get_resource::<ScriptTypeMap>()
            .is_some_and(|types| types.registration_set_active());
        if registering {
            return suspend_catalog(world, resources);
        }
        let Some(registration_revision) = script_registration_revision(world) else {
            return suspend_catalog(world, resources);
        };
        let Some(field_map_instance) = script_field_map_identity(world) else {
            return suspend_catalog(world, resources);
        };
        CatalogSourceIdentity {
            field_map_instance,
            registration_revision,
            rpc_schema_digest: world
                .get_resource::<crate::rpc::ScriptRpcInbox>()
                .map_or(0, |inbox| inbox.schema_digest()),
        }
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
    let discovered = discover_world_script_replication_catalog(world);
    match discovered {
        Ok(mut catalog) => {
            let digest = world
                .get_resource::<crate::rpc::ScriptRpcInbox>()
                .map_or(Ok(0), |inbox| inbox.network_schema_digest(&catalog));
            let digest = match digest {
                Ok(digest) => digest,
                Err(error) => {
                    return reject_local_catalog(
                        world,
                        resources,
                        source,
                        ScriptReplicationError::InvalidMetadata(error.to_string()),
                    );
                }
            };
            catalog.set_rpc_schema_digest(digest);
            activate_catalog(world, resources, source, catalog)
        }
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

pub(super) fn reset_protocol_state(
    world: &mut World,
    runtime: &mut EcsIrRuntimeState,
    client: &mut EcsIrClientReplication,
    server: &mut EcsIrServerReplication,
) -> Result<(), String> {
    if let Some(inbox) = world.get_resource_mut::<crate::rpc::ScriptRpcInbox>() {
        inbox.clear_pending();
    }
    if let Some(outbox) = world.get_resource_mut::<crate::rpc::entity_send::ScriptRpcOutbox>() {
        outbox.clear_pending();
    }
    let client_result = client
        .reset(world)
        .map_err(|error| format!("failed to reset ECS IR client state: {error}"));
    let registry_result = release_server_registry_domain(world);
    runtime.peers.clear();
    runtime.offers_sent.clear();
    runtime.accepted_generations.clear();
    runtime.pending_replies.clear();
    runtime.pending_assets.clear();
    runtime.initial_state = Default::default();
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
