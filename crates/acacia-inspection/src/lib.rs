//! Runtime inspection protocol, provider registry, and transport port.
//!
//! Each domain registers an [`InspectionProvider`] in [`InspectionRegistry`]
//! (either explicitly or through [`register_provider`] in a plugin's `build`),
//! and any session owner answers [`InspectionRequest`] snapshots and commands
//! through the [`InspectionTransport`] port without bespoke per-domain plumbing.

#![forbid(unsafe_code)]

#[cfg(feature = "profiler")]
pub mod profiler_provider;
mod protocol;
mod provider;
mod registry;
#[cfg(feature = "wire")]
pub mod remote;
mod transport;

pub use protocol::{
    GraphRevision, InspectionIdentity, InspectionRecord, InspectionReply, InspectionRequest, InspectionSnapshot,
    InspectionUnavailable, PlaySessionId,
};
pub use provider::{InspectionProvider, InspectionProviderError, history_record, identity, summary_record};
pub use registry::{InspectionProviderFactory, InspectionProviders, InspectionRegistry, register_provider};
#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
pub use remote::{
    ConnectionStatus, PendingReply, RemoteClientOptions, RemoteInspectConfig, RemoteInspectionClient,
    RemoteInspectionServer, RemoteServerError, parse_inspect_arg,
};
#[cfg(feature = "wire")]
pub use remote::{
    ENDPOINT_LOG_PREFIX, ENV_INSPECT_LISTEN, ENV_INSPECT_TOKEN, InspectToken, MAX_FRAME_BYTES,
    MAX_HANDSHAKE_FRAME_BYTES, PROTOCOL_VERSION, RemoteEndpoint, RemoteWireError, WireMessage,
};
pub use transport::{InspectionTransport, capture_scoped, command_scoped};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
