//! The crate's one integration test binary.

mod fingerprint;
mod registry_architecture;
mod registry_contract;
mod route_groups;
mod route_kinds;
mod route_names;
mod route_types;
mod similar_routes;
mod wire;
mod wire_ownership;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}
