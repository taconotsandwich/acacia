//! The crate's one integration test binary.

#[cfg(feature = "replication")]
mod authority;
#[cfg(feature = "native-script-replication")]
mod cross_module;
#[cfg(feature = "native-script-replication")]
mod native_replication;
mod net_core;
#[cfg(feature = "native-script-replication")]
mod rpc;
#[cfg(feature = "native-script-replication")]
mod schedule_ordering;
#[cfg(feature = "native-script-replication")]
mod script_support;
#[cfg(feature = "native-script-replication")]
mod w45_review;
