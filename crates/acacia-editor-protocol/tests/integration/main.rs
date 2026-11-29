//! The crate's one integration test binary.

mod fingerprint;
mod registry_architecture;
mod registry_contract;
mod route_kinds;
mod route_names;
mod route_types;
mod similar_routes;
mod wire;
mod wire_ownership;

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
