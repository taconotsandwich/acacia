//! Macro expansion targets for `acacia-net-derive`. Not part of the public API.

pub use crate::core::error::NetError;
pub use crate::core::message::{MessageTypeId, NetMessage};
pub use crate::core::net::ConnectionId;
pub use crate::core::net_serializable::{NetReader, NetSerializable, NetWriter};
pub use crate::core::wire::{
    Flags, NetFlags, NetWire, OptionElement, RpcWire, VecElement, WireShape, WireStruct, rpc_signature_id,
};
pub use crate::engine::NetMessageEngine;

#[cfg(feature = "replication")]
pub use crate::core::codec::{
    ReplicationCodecError, decode_bounded_value, encode_bounded_value_into, take_bounded_value,
};
#[cfg(feature = "replication")]
pub use crate::engine::ReplicatedEngine;
#[cfg(feature = "replication")]
pub use crate::replication::{Replicated, ReplicatedTypeId};

#[cfg(all(feature = "rpc", feature = "script-replication"))]
pub use crate::rpc::RpcContext;
#[cfg(feature = "native-script-replication")]
pub use crate::rpc::generated::{
    contract_path, decode_arguments, encode_arguments, method_id_bytes, script_type_id, send as send_script_rpc,
};
#[cfg(feature = "rpc")]
pub use crate::rpc::{ClientRpcMarker, RpcTarget, ServerRpcMarker};

pub fn writer_with_struct<T>(
    writer: &mut NetWriter<'_>,
    shape: &'static WireStruct,
    body: impl FnOnce(&mut NetWriter<'_>) -> Result<T, NetError>,
) -> Result<T, NetError> {
    writer.with_struct(shape, body)
}

pub fn writer_with_depth<T>(
    writer: &mut NetWriter<'_>,
    path: &str,
    body: impl FnOnce(&mut NetWriter<'_>) -> Result<T, NetError>,
) -> Result<T, NetError> {
    writer.with_depth(path, body)
}

pub fn reader_with_struct<T>(
    reader: &mut NetReader<'_>,
    shape: &'static WireStruct,
    body: impl FnOnce(&mut NetReader<'_>) -> Result<T, NetError>,
) -> Result<T, NetError> {
    reader.with_struct(shape, body)
}

pub fn reader_with_depth<T>(
    reader: &mut NetReader<'_>,
    path: &str,
    body: impl FnOnce(&mut NetReader<'_>) -> Result<T, NetError>,
) -> Result<T, NetError> {
    reader.with_depth(path, body)
}

pub fn reader_read_custom<T: NetSerializable>(reader: &mut NetReader<'_>) -> Result<T, NetError> {
    reader.read_custom()
}

pub fn wire_decode_error(message: impl core::fmt::Display) -> NetError {
    NetError::Transport(message.to_string())
}
