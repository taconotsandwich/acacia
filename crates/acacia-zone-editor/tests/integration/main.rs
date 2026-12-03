//! Host, shell, and runtime tests for `acacia-zone-editor`.

mod gizmos_and_handles;
mod linkage;
mod name_scope_and_layers;
mod profile_authoring;
mod query_debugger;
#[cfg(feature = "runtime")]
mod runtime_integration;
#[cfg(feature = "shell")]
mod shell_integration;
