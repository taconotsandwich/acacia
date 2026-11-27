#![forbid(unsafe_code)]
#[cfg(feature = "host")]
pub mod authoring_source;
#[cfg(feature = "host")]
mod host;
#[cfg(feature = "host")]
pub mod presentation;
#[cfg(feature = "host")]
pub mod project;
#[cfg(feature = "host")]
mod registration;
pub mod routes;
#[cfg(feature = "host")]
pub mod session;
#[cfg(feature = "shell")]
mod shell;
pub mod ui_document;
pub mod ui_style_properties;
