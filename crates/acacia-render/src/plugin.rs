use acacia_app::app::App;
use acacia_app::plugin::Plugin;
use acacia_ecs::Phase;
use acacia_loader::AssetServer;
use acacia_text::{FontLoader, FontSystem, GlyphAtlas};

use crate::camera::CameraViewportProviders;
use crate::depth_resolve::prepare_depth_resolve_gpu;
use crate::filters::prepare_filter_gpu;
use crate::graph::RhiRenderGraph;
#[cfg(feature = "immediate")]
use crate::immediate::prepare_immediate_draw_gpu;
use crate::material::{MaterialInstanceLoader, MaterialShaderLoader};
use crate::screen_capture::install_screen_capture;
use crate::settings::AcaciaRenderPipelineAsset;
use crate::sort_layers::{SortLayerSettings, SortLayers};
use crate::target_settings::{MultisampledTargetFormats, RenderTargetSettings};
use crate::view_history::{ViewHistoryStore, end_view_history_frame};
use acacia_ecs::TransformMotionResets;

/// Plugin that inserts a `RenderGraph` resource and registers render
/// components with the World and serialization registry.
pub struct RenderCorePlugin;

impl Plugin for RenderCorePlugin {
    fn build(&self, app: &mut App) {
        // Registering the settings applies their defaults, which install the
        // default target settings. Target settings set before this plugin
        // stay in force.
        let target_settings = app.world.remove_resource::<RenderTargetSettings>();
        app.register_settings::<AcaciaRenderPipelineAsset>();
        if let Some(target_settings) = target_settings {
            app.add_resource(target_settings);
        }
        let sort_layers = app.world.remove_resource::<SortLayers>();
        app.register_settings::<SortLayerSettings>();
        if let Some(sort_layers) = sort_layers {
            app.add_resource(sort_layers);
        }
        app.add_resource(RhiRenderGraph::new(0, 0));
        app.add_resource(ViewHistoryStore::default());
        if app.world.get_resource::<TransformMotionResets>().is_none() {
            app.add_resource(TransformMotionResets::default());
        }
        app.schedule.add_frame_end_system(end_render_frame);
        app.schedule
            .add_exclusive_system(Phase::EarlyUpdate, crate::config::switch_quality_level);
        app.schedule
            .add_exclusive_system(Phase::EarlyUpdate, crate::graphics::apply_graphics_options);
        // After every writer of the render target settings in the phase, so
        // the frame's readers see the sample count the device draws.
        app.schedule
            .add_exclusive_system(Phase::EarlyUpdate, crate::target_settings::fit_render_target_to_device);
        app.schedule
            .add_exclusive_system(Phase::PreRender, crate::frame_target::begin_frame_target);
        acacia_zone::engine::install_zones(&mut app.world);
        app.add_exclusive_system_to_set(Phase::PreRender, "PrepareZones", acacia_zone::engine::prepare_zones);
        app.schedule
            .configure_set_order(Phase::PreRender, "PropagateTransforms", "PrepareZones");
        MultisampledTargetFormats::register(&mut app.world, [crate::motion::MOTION_FORMAT]);
        prepare_depth_resolve_gpu(&mut app.world);
        prepare_filter_gpu(&mut app.world);
        app.schedule
            .add_exclusive_system(Phase::EarlyUpdate, prepare_depth_resolve_gpu);
        app.schedule
            .add_exclusive_system(Phase::EarlyUpdate, prepare_filter_gpu);
        #[cfg(feature = "immediate")]
        {
            #[cfg(not(feature = "server"))]
            {
                app.add_plugin(acacia_gizmos::GizmosPlugin);
                if app.world.get_resource::<crate::CameraRenderers>().is_none() {
                    app.add_resource(crate::CameraRenderers::default());
                }
                app.world
                    .resource_mut::<crate::CameraRenderers>()
                    .register_kind_initializer(crate::CameraSourceKind::Camera2D, insert_camera2d_immediate_overlay);
            }
            MultisampledTargetFormats::register(&mut app.world, crate::immediate::MULTISAMPLED_TARGETS);
            prepare_immediate_draw_gpu(&mut app.world);
            app.schedule
                .add_exclusive_system(Phase::EarlyUpdate, prepare_immediate_draw_gpu);
            crate::immediate::prepare_selection_outline_gpu(&mut app.world);
            app.schedule
                .add_exclusive_system(Phase::EarlyUpdate, crate::immediate::prepare_selection_outline_gpu);
        }
        if app.world.get_resource::<CameraViewportProviders>().is_none() {
            app.add_resource(CameraViewportProviders::new());
        }
        if app.world.get_resource::<RenderTargetSettings>().is_none() {
            app.add_resource(RenderTargetSettings::default());
        }
        if app.world.get_resource::<crate::Graphics>().is_none() {
            app.add_resource(crate::Graphics::default());
        }
        if app
            .world
            .get_resource::<crate::graphics_blit::GraphicsBlitQueue>()
            .is_none()
        {
            app.add_resource(crate::graphics_blit::GraphicsBlitQueue::new());
        }
        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "GraphicsBlit",
            crate::graphics_blit::execute_graphics_blits_system,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "GraphicsBlit", "ComputeDispatch");
        app.schedule
            .configure_set_order(Phase::PreRender, "GraphicsBlit", "FrustumCull");
        if app.world.get_resource::<crate::ColorVision>().is_none() {
            app.add_resource(crate::ColorVision::default());
        }
        if app.world.get_resource::<crate::RegisteredScriptFeatures>().is_none() {
            app.add_resource(crate::RegisteredScriptFeatures::default());
        }
        if app.world.get_resource::<crate::RenderPipelineEvents>().is_none() {
            app.add_resource(crate::RenderPipelineEvents::default());
        }
        install_screen_capture(&mut app.world);
        app.schedule
            .add_frame_end_system_to_set("ReadbackRelease", crate::screen_capture::drain_dropped_readbacks_system);
        app.world
            .register_component::<crate::world_text::TextRenderer>("TextRenderer");
        app.world
            .register_component::<crate::camera_overrides::CameraRenderOverrides>("CameraRenderOverrides");
        if let Some(mut registry) = app.world.get_resource_mut::<acacia_node::NodeComponentRegistry>() {
            crate::world_text::register_text_renderer_descriptor(&mut registry);
            crate::camera_overrides::register_camera_render_overrides_descriptor(&mut registry);
        }
        acacia_node::plugin::SceneAssetReferences::register(
            &mut app.world,
            crate::world_text::collect_world_text_scene_assets,
        );
        if app.world.get_resource::<FontSystem>().is_none() {
            app.add_resource(FontSystem::new());
        }
        // The plugin that inserts the atlas ends its frames, so they end once.
        if app.world.get_resource::<GlyphAtlas>().is_none() {
            app.add_resource(GlyphAtlas::new());
            app.schedule
                .add_frame_end_system(acacia_text::glyph_atlas_frame_end_system);
        }
        if app.world.get_resource::<crate::world_text::FontAssets>().is_none() {
            app.add_resource(crate::world_text::FontAssets::default());
        }
        if app
            .world
            .get_resource::<crate::world_text::WorldTextDrawList>()
            .is_none()
        {
            app.add_resource(crate::world_text::WorldTextDrawList::default());
        }
        app.schedule
            .add_exclusive_system(Phase::LateUpdate, crate::world_text::font_asset_sync_system);
        app.add_exclusive_system_to_set(
            Phase::PreRender,
            "PrepareWorldText",
            crate::world_text::world_text_prepare_system,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "PropagateTransforms", "PrepareWorldText");
        #[cfg(all(feature = "immediate", not(feature = "server")))]
        app.schedule
            .configure_set_order(Phase::PreRender, acacia_gizmos::COLLECT_GIZMOS_SET, "PrepareWorldText");
        if app.world.get_resource::<crate::RenderOutputPreparers>().is_none() {
            app.add_resource(crate::RenderOutputPreparers::default());
        }
        app.world.resource_mut::<crate::RenderOutputPreparers>().register(
            &[
                crate::world_text::WORLD_TEXT_FEATURE_ID,
                "acacia::sprites",
                "acacia::ui_world_space",
                #[cfg(feature = "immediate")]
                crate::immediate::IMMEDIATE_OVERLAY_FEATURE_ID,
            ],
            crate::world_text::world_text_gpu_upload_system,
        );
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let mut server = app.world.resource_mut::<AssetServer>();
            server.register_loader(FontLoader);
            server.register_loader(MaterialShaderLoader);
            server.register_loader(MaterialInstanceLoader);
            // What this world draws samples its textures, so without an image
            // loader they fail to load rather than draw as a stand-in.
            acacia_loader::engine::require_loader::<acacia_image::Texture>(&mut server);
        }
    }
}

#[cfg(all(feature = "immediate", not(feature = "server")))]
fn insert_camera2d_immediate_overlay(pipeline: &mut crate::AcaciaRenderer) {
    if !pipeline.has_feature(crate::immediate::IMMEDIATE_OVERLAY_FEATURE_ID) {
        pipeline.add_feature(Box::new(crate::AcaciaImmediateOverlayFeature));
    }
}

fn end_render_frame(world: &mut acacia_ecs::World) {
    end_view_history_frame(world);
    crate::output_stage::end_output_stage_frame(world);
    crate::camera_overrides::end_camera_override_frame(world);
    crate::pipeline::prune_reported_bad_renderers(world);
    world.end_transform_motion_frame();
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
