//! Host, shell, and runtime tests for `acacia-zone-editor`.

mod gizmos_and_handles;
mod linkage;
mod name_scope_and_layers;
mod profile_authoring;
mod profile_creation;
mod query_debugger;
#[cfg(feature = "runtime")]
mod runtime_integration;
#[cfg(feature = "shell")]
mod shell_integration;

/// Tests that open a project read the editor registry, and this binary runs
/// them in one process, in any order.
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(acacia_zone_editor::register);
}
