//! The crate's one integration test binary.

#[cfg(feature = "authority")]
mod authority;
#[cfg(all(
    feature = "authority",
    feature = "interest",
    feature = "native-script-replication",
    feature = "replication"
))]
mod cross_module;
#[cfg(feature = "native-script-replication")]
mod native_replication;
mod net_core;
#[cfg(all(feature = "interest", feature = "native-script-replication"))]
mod rpc;
#[cfg(all(
    feature = "authority",
    feature = "interest",
    feature = "native-script-replication",
    feature = "replication"
))]
mod schedule_ordering;
#[cfg(feature = "native-script-replication")]
mod script_support;
#[cfg(all(feature = "authority", feature = "interest", feature = "native-script-replication"))]
mod w45_review;
