#![forbid(unsafe_code)]

#[cfg(feature = "runtime")]
mod bake;
#[cfg(feature = "host")]
mod host;
#[cfg(feature = "routes")]
pub mod routes;
