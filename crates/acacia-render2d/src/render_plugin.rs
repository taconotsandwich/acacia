//! `SpriteRenderPlugin` — registers the 2D sprite render feature into the
//! render pipeline.
//!
//! Lives in the same crate as the data foundation (`SpritePlugin`) but is a
//! distinct plugin so headless / server builds that don't initialise the GPU
//! pipeline can opt out by bundling only `SpritePlugin`.

use acacia_app::{App, Plugin};
use acacia_render::RenderPipeline;

use crate::atlas_upload::register_atlas_upload_system;
use crate::frame_prep::register_frame_prep_system;
use crate::render_feature::{SpriteRenderFeature, SPRITE_COLOR_TARGET};
use crate::render_resources::register_lazy_init_system;
use crate::view_uniform::register_view_uniform_system;

pub struct SpriteRenderPrepPlugin;

impl Plugin for SpriteRenderPrepPlugin {
    fn build(&self, app: &mut App) {
        register_sprite_render_prep(app);
    }
}

/// Adds `SpriteRenderFeature` to the active `RenderPipeline` resource (if
/// present) and registers the lazy-init system that builds the cached GPU
/// `SpriteRenderResources` once `GpuDevice` is available. Both are no-ops
/// when their prerequisites are missing — safe to bundle unconditionally.
pub struct SpriteRenderPlugin;

impl Plugin for SpriteRenderPlugin {
    fn build(&self, app: &mut App) {
        let light2d_active = light2d_active(&app.world);
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            insert_sprite_feature(pipeline, light2d_active);
        } else {
            tracing::warn!(
                "SpriteRenderPlugin: RenderPipeline resource missing; sprite render feature not registered"
            );
        }
        register_sprite_render_prep(app);
    }
}

fn register_sprite_render_prep(app: &mut App) {
    register_lazy_init_system(app);
    register_view_uniform_system(app);
    register_atlas_upload_system(app);
    register_frame_prep_system(app);
}

#[cfg(feature = "lighting-2d")]
fn light2d_active(world: &acacia_ecs::World) -> bool {
    world
        .get_resource::<acacia_light2d::Light2DActive>()
        .is_some()
}

#[cfg(not(feature = "lighting-2d"))]
fn light2d_active(_world: &acacia_ecs::World) -> bool {
    false
}

fn insert_sprite_feature(pipeline: &mut RenderPipeline, light2d_active: bool) {
    let lit_target = if light2d_active {
        Some(SPRITE_COLOR_TARGET)
    } else {
        None
    };
    if let (Some(target), Some(light2d_index)) =
        (lit_target, pipeline.feature_index("acacia::light2d"))
    {
        pipeline.insert_feature(
            light2d_index,
            Box::new(SpriteRenderFeature::with_target(target)),
        );
        return;
    }
    if let Some(composite_index) = pipeline.feature_index("acacia::composite") {
        let insert_index = pipeline
            .feature_index("acacia::ui_overlay")
            .unwrap_or(composite_index);
        pipeline.insert_feature(
            insert_index,
            Box::new(SpriteRenderFeature::with_target(
                lit_target.unwrap_or("ldr"),
            )),
        );
    } else {
        let feature = lit_target
            .map(SpriteRenderFeature::with_target)
            .unwrap_or_default();
        pipeline.add_feature(Box::new(feature));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_render::feature::{PipelineSlot, RenderFeature};
    use acacia_render::graph::RenderGraph;

    struct TestFeature {
        id: &'static str,
    }

    impl RenderFeature for TestFeature {
        fn id(&self) -> &'static str {
            self.id
        }

        fn name(&self) -> &str {
            self.id
        }

        fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
    }

    #[test]
    fn plugin_no_op_without_render_pipeline() {
        let mut app = App::new();
        app.add_plugin(SpriteRenderPlugin);
    }

    #[test]
    fn plugin_registers_feature_when_pipeline_present() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(SpriteRenderPlugin);
        let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
        assert!(
            ids.contains(&"acacia::render2d"),
            "SpriteRenderPlugin failed to register acacia::render2d into RenderPipeline; \
             features: {ids:?}"
        );
        assert_eq!(pipeline.feature_count(), 1);
    }

    #[test]
    fn prep_plugin_does_not_register_feature() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(SpriteRenderPrepPlugin);
        let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
        assert_eq!(pipeline.feature_count(), 0);
    }

    #[test]
    fn plugin_targets_ldr_before_ui_when_composite_pipeline_present() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::tonemap",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::ui_overlay",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::composite",
        }));

        insert_sprite_feature(&mut pipeline, false);

        let info = pipeline.feature_info();
        let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
        assert_eq!(
            ids,
            vec![
                "acacia::tonemap",
                "acacia::render2d",
                "acacia::ui_overlay",
                "acacia::composite"
            ]
        );
        let sprite = info
            .iter()
            .find(|feature| feature.id == "acacia::render2d")
            .expect("sprite feature should be registered");
        assert!(sprite
            .produces
            .contains(&PipelineSlot::Color("ldr".to_string())));
    }

    #[test]
    fn plugin_targets_sprite_color_when_light2d_active() {
        let mut pipeline = RenderPipeline::new();

        insert_sprite_feature(&mut pipeline, true);

        let sprite = pipeline
            .feature_info()
            .into_iter()
            .find(|feature| feature.id == "acacia::render2d")
            .expect("sprite feature should be registered");
        assert!(sprite
            .produces
            .contains(&PipelineSlot::Color("sprite_color".to_string())));
    }

    #[test]
    fn plugin_inserts_before_light2d_when_lighting_feature_present() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::light2d::shadow",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::light2d",
        }));

        insert_sprite_feature(&mut pipeline, true);

        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
        assert_eq!(
            ids,
            vec![
                "acacia::light2d::shadow",
                "acacia::render2d",
                "acacia::light2d"
            ]
        );
    }
}
