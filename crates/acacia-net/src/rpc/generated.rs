use super::{RpcTarget, ScriptRpcError, ScriptRpcInbox, script_commands::ScriptRpcRequest};
use crate::replication::{
    EcsIrReplicationStatus, NetworkEntityMappings, NetworkEntityRegistry, NetworkScriptCommands,
    NetworkScriptExt, ReplicationBridgeSession, script::NativeScriptReplication,
};
use acacia_ecs::Component;
use acacia_script_rs::rpc::{ScriptRpcInvocationError, ScriptRpcMethods};
use acacia_script_rs::{ScriptCtx, lifecycle::NativeScriptStates};
use serde::{Serialize, de::DeserializeOwned};

pub const fn method_id(name: &str) -> u64 {
    xxhash_rust::const_xxh3::xxh3_64(name.as_bytes())
}

pub const fn method_id_bytes(bytes: &[u8]) -> u64 {
    xxhash_rust::const_xxh3::xxh3_64(bytes)
}

pub const fn contract_path<const N: usize>(contract: &str, method: &str) -> [u8; N] {
    assert!(N == contract.len() + method.len() + 2);
    let mut result = [0; N];
    let mut index = 0;
    while index < contract.len() {
        result[index] = contract.as_bytes()[index];
        index += 1;
    }
    result[index] = b':';
    result[index + 1] = b':';
    index = 0;
    while index < method.len() {
        result[contract.len() + 2 + index] = method.as_bytes()[index];
        index += 1;
    }
    result
}

pub const fn script_type_id(name: &str) -> u64 {
    xxhash_rust::const_xxh64::xxh64(name.as_bytes(), 0)
}

/// Encodes an RPC's arguments as a C# sender does: an entity an
/// [`EntityRef`](super::wire::EntityRef) names goes out as its network id
/// and a dead one as none, while a live entity without a network identity
/// cannot be named.
pub fn encode_arguments<T: Serialize>(
    ctx: &ScriptCtx<'_>,
    arguments: &T,
    payload: &mut Vec<u8>,
) -> Result<(), ScriptRpcError> {
    super::wire::encode_with_entities(arguments, payload, |entity| {
        if !ctx.is_alive(entity) {
            return Ok(None);
        }
        ctx.network_identity(entity)
            .map(|identity| Some(identity.network_id))
            .ok_or(ScriptRpcError::EntityNotNetworked)
    })
}

/// Decodes an RPC's arguments as a C# receiver does: a network id an
/// [`EntityRef`](super::wire::EntityRef) carries becomes the live local
/// entity it names, or none. Resolving one needs the replication mappings,
/// so a host that exposes neither to scripts rejects the call.
pub fn decode_arguments<T: DeserializeOwned>(
    ctx: &ScriptCtx<'_>,
    arguments: &[u8],
) -> Result<T, ScriptRpcInvocationError> {
    super::wire::decode_with_entities(arguments, |id| {
        if ctx.resource::<NetworkEntityRegistry>().is_none()
            && ctx.resource::<NetworkEntityMappings>().is_none()
        {
            tracing::warn!(
                "an EntityRef RPC argument cannot be resolved: the host exposes neither \
                 NetworkEntityRegistry nor NetworkEntityMappings to scripts"
            );
            return Err(ScriptRpcInvocationError::InvalidArguments);
        }
        Ok(ctx.network_entity(id))
    })
}

pub fn send<T: Component + ScriptRpcMethods>(
    ctx: &ScriptCtx<'_>,
    method: u64,
    target: Option<RpcTarget>,
    payload: &[u8],
) -> Result<(), ScriptRpcError> {
    if payload.len() > super::MAX_SCRIPT_RPC_PAYLOAD_BYTES {
        return Err(ScriptRpcError::Capacity);
    }
    if !ctx.has::<T>() {
        return Err(ScriptRpcError::UnknownEntity);
    }
    let expected = T::rpc_methods()
        .iter()
        .find(|entry| entry.id == method)
        .ok_or(ScriptRpcError::UnknownMethod)?;
    if ctx
        .resource::<ScriptRpcInbox>()
        .and_then(|inbox| inbox.method(method))
        != Some(*expected)
    {
        return Err(ScriptRpcError::UnknownMethod);
    }
    let script_type = acacia_scripting_core::ScriptTypeId(expected.script_type);
    let component = ctx
        .resource::<NativeScriptReplication>()
        .and_then(|native| {
            native
                .registry
                .get(script_type)
                .and_then(|entry| entry.component_type_id())
        })
        .ok_or(ScriptRpcError::UnknownEntity)?;
    let attachment = ctx
        .resource::<NativeScriptStates>()
        .and_then(|states| states.attachment_identity(ctx.entity(), component))
        .ok_or(ScriptRpcError::UnknownEntity)?;
    let bridge = ctx
        .resource::<ReplicationBridgeSession>()
        .ok_or(ScriptRpcError::PeerNotReady)?;
    let status = ctx.resource::<EcsIrReplicationStatus>();
    #[cfg(feature = "interest")]
    let interest = ctx.resource::<crate::interest::InterestTracker>();
    super::admission::SendState {
        bridge: &bridge,
        status,
        identity: ctx.network_identity(ctx.entity()),
        #[cfg(feature = "interest")]
        interest,
    }
    .recipients(ctx.entity(), *expected, target)?;
    let generation = bridge.status().generation;
    drop(bridge);
    ctx.resource::<NetworkScriptCommands>()
        .ok_or(ScriptRpcError::CommandsUnavailable)?
        .send_rpc(ScriptRpcRequest {
            permit: None,
            entity: ctx.entity(),
            method,
            target,
            payload: payload.to_vec(),
            generation,
            managed_attachment: None,
            native_attachment: Some((script_type, attachment)),
        })
}
