//! `VideoPlugin`: registers the video clip loader, playback state, and (with
//! the `ui` feature) the systems that drive `<Video>` UI elements.

use acacia_app::{App, Plugin};
use acacia_loader::AssetServer;

use crate::clip::VideoClipLoader;
use crate::instance::VideoState;
#[cfg(feature = "ui")]
use crate::ui::VideoUiScratch;

/// Marker resource: the `VideoClipLoader` has been registered with the asset
/// server (guards against double-registration across plugin reinstalls).
struct VideoLoaderRegistered;
impl acacia_ecs::Resource for VideoLoaderRegistered {}

/// Schedule marker so UI systems are registered exactly once.
#[cfg(feature = "ui")]
struct VideoSystemsRegistered;

/// Schedule marker so the in-world system is registered exactly once.
#[cfg(feature = "world")]
struct VideoWorldSystemsRegistered;

pub struct VideoPlugin;

impl Plugin for VideoPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<VideoState>().is_none() {
            app.add_resource(VideoState::new());
        }

        if app.world.get_resource::<VideoLoaderRegistered>().is_none()
            && app.world.get_resource::<AssetServer>().is_some()
        {
            let server = app
                .world
                .get_resource_mut::<AssetServer>()
                .expect("AssetServer present per the guard above");
            server.register_loader(VideoClipLoader);
            app.add_resource(VideoLoaderRegistered);
        }

        #[cfg(feature = "ui")]
        if app.world.get_resource::<VideoUiScratch>().is_none() {
            app.add_resource(VideoUiScratch::new());
        }

        #[cfg(feature = "ui")]
        if app.schedule.insert_marker::<VideoSystemsRegistered>() {
            app.add_exclusive_system(acacia_ecs::Phase::LateUpdate, crate::ui::ui_video_system);
            app.add_exclusive_system(
                acacia_ecs::Phase::PreRender,
                crate::ui::video_ui_bind_system,
            );
        }

        #[cfg(feature = "world")]
        {
            app.world
                .register_component::<crate::components::VideoPlayer>("VideoPlayer");
            // Register the node descriptor so a saved world containing a
            // VideoPlayer resolves a descriptor (and the editor's "Add
            // Component" menu offers it). No-op if no NodeComponentRegistry is
            // present (e.g. a runtime app without the node/editor layer).
            if let Some(registry) = app
                .world
                .get_resource_mut::<acacia_node::NodeComponentRegistry>()
            {
                crate::node_descriptors::register_video_descriptors(registry);
            }
            if app
                .world
                .get_resource::<crate::world::WorldVideoTextures>()
                .is_none()
            {
                app.add_resource(crate::world::WorldVideoTextures::new());
            }
            // The fullscreen-cutscene render pass reads this; default-disabled.
            if app
                .world
                .get_resource::<acacia_render::VideoCutscene>()
                .is_none()
            {
                app.add_resource(acacia_render::VideoCutscene::default());
            }
            // LateUpdate (before PreRender's collect_draw_lists, which re-uploads
            // the dirty runtime texture to the GPU and rebinds the material).
            if app.schedule.insert_marker::<VideoWorldSystemsRegistered>() {
                app.add_exclusive_system(
                    acacia_ecs::Phase::LateUpdate,
                    crate::world::video_world_system,
                );
            }
            // NOTE: the fullscreen-cutscene render-graph splice lives in the
            // separate `VideoCutsceneRenderPlugin` (mirroring SpriteRenderPlugin /
            // TilemapRenderPlugin), so a headless descriptor-only build -- e.g. the
            // editor's `build_builtin_manifest` harvest -- can install `VideoPlugin`
            // without dragging in (or warning about a missing) RenderPipeline.
        }
    }
}

/// Splices the fullscreen-cutscene pass into the render graph so a
/// [`VideoRenderMode::CameraNearPlane`](crate::components::VideoRenderMode)
/// player's frames are actually drawn over the 3D rendered world.
///
/// This is the GPU half of the in-world video integration: it requires an
/// [`acacia_render::RenderPipeline`] (created by a render-backend plugin such as
/// `UnlitPlugin`), so it is kept out of [`VideoPlugin`] for the same reason
/// `SpriteRenderPlugin` is kept out of `SpritePlugin` -- a headless build (the
/// editor's descriptor-manifest harvest, a logic-only server) installs
/// [`VideoPlugin`] alone and never touches the render graph.
///
/// Add this AFTER `UiPlugin` and the render-backend plugin. The cutscene must
/// run after `tonemap` and before `ui_overlay` (so UI draws on top); installing
/// after `UiPlugin` guarantees `ui_overlay` already exists, so the splice lands
/// at `tonemap -> video_cutscene -> ui_overlay`. If installed before `UiPlugin`,
/// the cutscene lands at `tonemap + 1` and `UiPlugin` later pushes it to
/// `tonemap + 2` -- after the overlay, so the video would cover the UI (it still
/// renders; only the layering is wrong).
#[cfg(feature = "world")]
pub struct VideoCutsceneRenderPlugin {
    target: &'static str,
}

#[cfg(feature = "world")]
impl VideoCutsceneRenderPlugin {
    pub fn new(target: &'static str) -> Self {
        Self { target }
    }

    pub fn ldr() -> Self {
        Self::new("ldr")
    }
}

#[cfg(feature = "world")]
impl Plugin for VideoCutsceneRenderPlugin {
    fn build(&self, app: &mut App) {
        // The cutscene pass reads this resource (default-disabled). `VideoPlugin`
        // also inserts it, but this plugin may be added without it (or before
        // it), so insert defensively here too.
        if app
            .world
            .get_resource::<acacia_render::VideoCutscene>()
            .is_none()
        {
            app.add_resource(acacia_render::VideoCutscene::default());
        }

        match app
            .world
            .get_resource_mut::<acacia_render::RenderPipeline>()
        {
            Some(pipeline) => {
                let info = pipeline.feature_info();
                if !info.iter().any(|f| f.id == "acacia::video_cutscene") {
                    let idx = cutscene_insert_index(&info, pipeline.feature_count());
                    pipeline.insert_feature(
                        idx,
                        Box::new(acacia_material::VideoCutsceneFeature::new(self.target)),
                    );
                }
            }
            // No RenderPipeline: a CameraNearPlane player would decode and publish
            // frames that nothing draws. Adding *this* plugin without a pipeline is
            // a genuine misconfiguration (unlike installing bare `VideoPlugin`), so
            // warn. Add it after the render-backend plugin (e.g. UnlitPlugin).
            None => tracing::warn!(
                "VideoCutsceneRenderPlugin: no RenderPipeline present at build; the fullscreen \
                 cutscene pass was not registered. Add it after the render-backend plugin."
            ),
        }
    }
}

/// Index at which to splice the cutscene feature: the `ui_overlay` slot when UI
/// is present (so the cutscene draws under the UI), else just after `tonemap`,
/// else the end. Inserting at the `ui_overlay` index pushes `ui_overlay` one
/// slot later, yielding `tonemap -> video_cutscene -> ui_overlay -> composite`.
#[cfg(feature = "world")]
fn cutscene_insert_index(
    info: &[acacia_render::feature::FeatureInfo],
    feature_count: usize,
) -> usize {
    info.iter()
        .position(|f| f.id == "acacia::ui_overlay")
        .or_else(|| {
            info.iter()
                .position(|f| f.id == "acacia::tonemap")
                .map(|i| i + 1)
        })
        .unwrap_or(feature_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_loader::AssetLoaderPlugin;

    #[test]
    fn plugin_installs_state_and_loader() {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(VideoPlugin);

        assert!(app.world.get_resource::<VideoState>().is_some());
        assert!(app.world.get_resource::<VideoLoaderRegistered>().is_some());
    }

    #[test]
    #[cfg(feature = "ui")]
    fn reinstall_is_idempotent() {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(VideoPlugin);
        app.add_plugin(VideoPlugin);

        // Marker stays set after the first install.
        assert!(!app.schedule.insert_marker::<VideoSystemsRegistered>());
    }

    #[test]
    #[cfg(feature = "ui")]
    fn plugin_installs_video_ui_scratch() {
        let mut app = App::new();
        app.add_plugin(VideoPlugin);

        assert!(app.world.get_resource::<VideoUiScratch>().is_some());
    }

    #[cfg(feature = "world")]
    #[test]
    fn cutscene_splice_lands_before_ui_overlay() {
        use acacia_render::feature::FeatureInfo;
        fn fi(id: &'static str) -> FeatureInfo {
            FeatureInfo {
                id,
                name: String::new(),
                description: String::new(),
                enabled: true,
                requires: Vec::new(),
                produces: Vec::new(),
            }
        }

        // With UI present: insert at the ui_overlay slot (so the cutscene ends
        // up between tonemap and ui_overlay).
        let with_ui = [
            fi("acacia::tonemap"),
            fi("acacia::ui_overlay"),
            fi("acacia::composite"),
        ];
        assert_eq!(cutscene_insert_index(&with_ui, with_ui.len()), 1);

        // No UI: just after tonemap.
        let no_ui = [fi("acacia::tonemap"), fi("acacia::composite")];
        assert_eq!(cutscene_insert_index(&no_ui, no_ui.len()), 1);

        // Neither anchor: append.
        let bare = [fi("acacia::gbuffer"), fi("acacia::lighting")];
        assert_eq!(cutscene_insert_index(&bare, bare.len()), 2);
    }

    #[cfg(feature = "world")]
    #[test]
    fn render_plugin_splices_cutscene_feature_once() {
        let mut app = App::new();
        app.add_resource(acacia_render::RenderPipeline::new());
        app.add_plugin(VideoCutsceneRenderPlugin::ldr());
        // Adding it twice must not duplicate the feature.
        app.add_plugin(VideoCutsceneRenderPlugin::ldr());

        let pipeline = app.world.resource::<acacia_render::RenderPipeline>();
        let cutscene_features = pipeline
            .feature_info()
            .iter()
            .filter(|f| f.id == "acacia::video_cutscene")
            .count();
        assert_eq!(cutscene_features, 1);
        // The resource the pass reads is present (default-disabled).
        assert!(app
            .world
            .get_resource::<acacia_render::VideoCutscene>()
            .is_some());
    }

    #[cfg(feature = "world")]
    #[test]
    fn render_plugin_without_pipeline_is_noop() {
        // No RenderPipeline present: the plugin warns but does not panic, and the
        // cutscene resource is still inserted (so the world system has a sink).
        let mut app = App::new();
        app.add_plugin(VideoCutsceneRenderPlugin::ldr());
        assert!(app
            .world
            .get_resource::<acacia_render::RenderPipeline>()
            .is_none());
        assert!(app
            .world
            .get_resource::<acacia_render::VideoCutscene>()
            .is_some());
    }
}
