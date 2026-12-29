//! Shared tilemap editor core: the dimension-neutral stroke model, paint
//! modes, session brush facade, palette page, and dimension-parameterized
//! editor routes shared by the 2D and 3D tilemap packages.

#![forbid(unsafe_code)]

pub mod brush;
pub mod dimension;
#[cfg(feature = "host")]
pub mod host;
pub mod routes;
pub mod stroke;

#[cfg(feature = "plugin")]
acacia_editor_rs::package_asset!("Palette.html");

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "routes")]
    routes::register(_registry);
    #[cfg(feature = "host")]
    host::register(_registry);
}

#[cfg(all(test, feature = "host"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        register(registry);
        host::register_test_handlers(registry);
    });
}
