//! Runtime inspection protocol, provider registry, and transport port.
//!
//! Each domain registers an [`InspectionProvider`] in [`InspectionRegistry`]
//! (either explicitly or through [`LINKED_INSPECTION_PROVIDERS`]), and any
//! session owner answers [`InspectionRequest`] snapshots and commands through
//! the [`InspectionTransport`] port without bespoke per-domain plumbing.

// `linkme::distributed_slice` expands `#[link_section]` in generated macro code,
// so this crate cannot carry `#![forbid(unsafe_code)]` (`just lint unsafe`
// recognizes `distributed_slice]`), though it contains no `unsafe` code of its own.

#[cfg(feature = "profiler")]
pub mod profiler_provider;
mod protocol;
mod provider;
mod registry;
mod transport;

pub use linkme;
pub use protocol::{
    GraphRevision, InspectionIdentity, InspectionRecord, InspectionReply, InspectionRequest, InspectionSnapshot,
    InspectionUnavailable, PlaySessionId,
};
pub use provider::{InspectionProvider, history_record, identity, summary_record};
pub use registry::{InspectionProviderFactory, InspectionRegistry, LINKED_INSPECTION_PROVIDERS};
pub use transport::{InspectionTransport, capture_scoped, command_scoped};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
