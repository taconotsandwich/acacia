//! Authenticated TCP and WebSocket remote inspection protocol, client, and server.

#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
pub mod client;
#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
pub mod server;
#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
mod socket_io;
pub mod wire;

#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
pub use client::{ConnectionStatus, PendingReply, RemoteClientOptions, RemoteInspectionClient};
#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
pub use server::{RemoteInspectConfig, RemoteInspectionServer, RemoteServerError, parse_inspect_arg};
#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
pub use socket_io::{SingleReadStream, poll_websocket_message};
pub use wire::{
    ENDPOINT_LOG_PREFIX, ENV_INSPECT_LISTEN, ENV_INSPECT_TOKEN, FrameReader, InspectToken, MAX_FRAME_BYTES,
    MAX_HANDSHAKE_FRAME_BYTES, PROTOCOL_VERSION, RemoteEndpoint, RemoteWireError, WireMessage, decode_frame,
    decode_message, encode_frame, encode_message, parse_inspect_socket_addr, read_frame, write_frame,
};
