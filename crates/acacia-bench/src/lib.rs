#![forbid(unsafe_code)]

pub mod registry;
pub const PACKAGE_NAME: &str = env!("CARGO_PKG_NAME");
