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
#[cfg(feature = "script-bridge")]
mod ffi;
#[cfg(feature = "interpolation")]
mod interpolation;
#[cfg(feature = "native-script-replication")]
mod native_replication;
mod net_core;
#[cfg(feature = "prediction")]
mod prediction;
#[cfg(feature = "replication")]
mod replication;
#[cfg(feature = "replication")]
mod replication_budget;
#[cfg(feature = "rpc")]
mod rpc;
#[cfg(all(
    feature = "authority",
    feature = "interest",
    feature = "interpolation",
    feature = "native-script-replication",
    feature = "replication",
    feature = "rpc"
))]
mod schedule_ordering;
#[cfg(feature = "native-script-replication")]
mod script_support;
#[cfg(all(feature = "authority", feature = "interest", feature = "native-script-replication"))]
mod w45_review;
