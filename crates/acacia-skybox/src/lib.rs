//! Skybox rendering, cubemap reflections, SH ambient.
//!
//! The skybox render feature is defined in `acacia-material` and re-exported
//! here as the skybox-focused public Rust entrypoint.

use acacia_app::{App, Plugin};

pub use acacia_material::skybox_feature::{SkyboxFeature, SkyboxParams, SkyboxPipelineRes};
pub use acacia_render3d::skybox::Skybox;

/// Inserts the active skybox resource used by `SkyboxFeature`.
///
/// The material render stack owns the feature itself; this plugin supplies the
/// runtime skybox state for worlds that want to configure it explicitly.
pub struct SkyboxPlugin;

impl Plugin for SkyboxPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<Skybox>().is_none() {
            app.add_resource(Skybox::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_app::App;

    #[test]
    fn skybox_plugin_inserts_default_resource() {
        let mut app = App::new();
        app.add_plugin(SkyboxPlugin);

        let skybox = app.world.resource::<Skybox>();
        assert!(!skybox.enabled);
    }
}
