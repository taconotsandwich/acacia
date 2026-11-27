//! The crate's one integration test binary.

#[cfg(feature = "authority")]
mod authority;
#[cfg(all(
    feature = "authority",
    feature = "interest",
    feature = "replication",
    feature = "interpolation",
    feature = "prediction",
    feature = "rpc"
))]
mod cross_module;
#[cfg(feature = "script-bridge")]
mod ffi;
#[cfg(feature = "interpolation")]
mod interpolation;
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
    feature = "replication",
    feature = "interpolation",
    feature = "rpc",
))]
mod schedule_ordering;
#[cfg(all(feature = "authority", feature = "interest", feature = "replication"))]
mod w45_review;

#[cfg(feature = "native-script-replication")]
mod native_replication;
