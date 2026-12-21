use super::{RpcTarget, ScriptRpcError, ScriptRpcInbox, script_commands::ScriptRpcRequest};
use crate::core::error::NetError;
use crate::core::net_serializable::{NetCodecError, NetReader, NetWriter};
use crate::core::wire;
use crate::replication::{
    EcsIrReplicationStatus, NetworkEntityMappings, NetworkEntityRegistry, NetworkScriptCommands, NetworkScriptExt,
    ReplicationBridgeSession, script::NativeScriptReplication,
};
use acacia_ecs::Component;
use acacia_script_host::{ctx::ScriptCtx, lifecycle::NativeScriptStates};
use acacia_script_host::{rpc::ScriptRpcInvocationError, rpc::ScriptRpcMethods};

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

/// Resolve each entity while writing the argument that contains it.
pub fn encode_arguments(
    ctx: &ScriptCtx<'_>,
    payload: &mut Vec<u8>,
    write: impl FnOnce(&mut NetWriter<'_>) -> Result<(), NetError>,
) -> Result<(), NetError> {
    wire::write_payload(
        payload,
        &mut |entity| {
            if !ctx.is_alive(entity) {
                return Ok(None);
            }
            ctx.network_identity(entity)
                .map(|identity| std::num::NonZeroU64::new(identity.network_id))
                .ok_or(NetCodecError::EntityNotNetworked)
        },
        write,
    )
    .map_err(|error| {
        match error {
            NetCodecError::EntityNotNetworked => ScriptRpcError::EntityNotNetworked,
            _ => ScriptRpcError::Capacity,
        }
        .into_net_error()
    })
}

/// Only a present network identity needs a replication table.
pub fn decode_arguments<T>(
    ctx: &ScriptCtx<'_>,
    arguments: &[u8],
    read: impl FnOnce(&mut NetReader<'_>) -> Result<T, NetError>,
) -> Result<T, ScriptRpcInvocationError> {
    wire::read_payload(
        arguments,
        Some(&mut |id| {
            if ctx.resource::<NetworkEntityRegistry>().is_none() && ctx.resource::<NetworkEntityMappings>().is_none() {
                return Err(NetCodecError::MissingEntityMap);
            }
            Ok(ctx.network_entity(id.get()))
        }),
        read,
    )
    .map_err(|_| ScriptRpcInvocationError::InvalidArguments)
}

pub fn send<T: Component + ScriptRpcMethods>(
    ctx: &ScriptCtx<'_>,
    method: u64,
    target: Option<RpcTarget>,
    payload: &[u8],
) -> Result<(), NetError> {
    send_detailed::<T>(ctx, method, target, payload).map_err(ScriptRpcError::into_net_error)
}

fn send_detailed<T: Component + ScriptRpcMethods>(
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
    if ctx.resource::<ScriptRpcInbox>().and_then(|inbox| inbox.method(method)) != Some(*expected) {
        return Err(ScriptRpcError::UnknownMethod);
    }
    let script_type = acacia_scripting_core::ScriptTypeId::from_raw_unchecked(expected.script_type);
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
