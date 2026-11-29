//! The acacia-rendering3d package's editor. It describes the 3D cameras a
//! Play session draws with, reads the project's imported meshes and
//! materials into the worlds drawn outside the World View, draws the World
//! View's 3D world, bakes the saved world's lighting, composes 3D world
//! transforms, frames model thumbnails, reads the meshes of loaded models
//! and creates primitive mesh assets, registering with the editor runtime
//! and host rather than either knowing 3D rendering.

#![forbid(unsafe_code)]

#[cfg(feature = "runtime")]
mod camera_status;
#[cfg(feature = "project-tests")]
mod editor_capture;
#[cfg(feature = "runtime")]
mod imported_assets;
#[cfg(feature = "host")]
mod lighting;
#[cfg(feature = "host")]
mod lighting_bakes;
#[cfg(feature = "host")]
mod model_meshes;
#[cfg(feature = "host")]
#[doc(hidden)]
pub mod model_thumbnails;
#[cfg(feature = "host")]
mod primitive_meshes;
#[cfg(any(feature = "runtime", feature = "world-view"))]
mod projection;
#[cfg(feature = "tweening")]
mod tween_preview;
#[cfg(feature = "host")]
mod world_transform_3d;
#[cfg(feature = "world-view")]
#[doc(hidden)]
pub mod world_view;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    camera_status::register(_registry);
    #[cfg(feature = "project-tests")]
    editor_capture::register(_registry);
    #[cfg(feature = "runtime")]
    imported_assets::register(_registry);
    #[cfg(feature = "tweening")]
    tween_preview::register(_registry);
    #[cfg(feature = "host")]
    lighting_bakes::schema::register(_registry);
    #[cfg(feature = "host")]
    primitive_meshes::register(_registry);
    #[cfg(feature = "host")]
    world_transform_3d::register(_registry);
    #[cfg(feature = "host")]
    lighting_bakes::register(_registry);
    #[cfg(feature = "host")]
    model_meshes::register(_registry);
    #[cfg(feature = "host")]
    model_thumbnails::register(_registry);
    #[cfg(feature = "world-view")]
    world_view::register(_registry);
}

#[cfg(all(test, feature = "host"))]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
