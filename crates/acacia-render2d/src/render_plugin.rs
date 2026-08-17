//! Plugins for the shared 2D render feature and sprite frame preparation.
//!
//! Lives in the same crate as the data foundation (`SpritePlugin`) but is a
//! distinct plugin so headless / server builds that don't initialise the GPU
//! pipeline can opt out by bundling only `SpritePlugin`.

use acacia_app::{App, Plugin};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::RenderPipeline;

use crate::atlas_upload::register_atlas_upload_system;
use crate::frame_prep::register_frame_prep_system;
use crate::render_feature::{RenderDrawRegistry2D, RenderFeature2D, SPRITE_COLOR_TARGET};
use crate::render_resources::register_lazy_init_system;
use crate::view_uniform::register_view_uniform_system;

pub struct SpriteRenderPrepPlugin;

impl Plugin for SpriteRenderPrepPlugin {
    fn build(&self, app: &mut App) {
        register_sprite_render_prep(app);
    }
}

/// Installs Acacia's one 2D painter pass and the sprite preparation that feeds it.
pub struct RenderPlugin2D;

impl Plugin for RenderPlugin2D {
    fn build(&self, app: &mut App) {
        let light2d_active = light2d_active(&app.world);
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            insert_render2d_feature(pipeline, light2d_active);
        } else {
            tracing::warn!(
                "RenderPlugin2D: RenderPipeline resource missing; 2D render feature not registered"
            );
        }
        register_sprite_render_prep(app);
        // Register the one authored feature this package owns. RenderPlugin2D is
        // only added when the composition includes acacia-rendering2d, so the
        // registry mirrors the compiled package composition by construction.
        register_authored_feature_constructors(RenderFeatureConstructorRegistry::ensure_in(
            &mut app.world,
        ));
    }
}

/// Register the constructor for the one authored feature `acacia-rendering2d` owns
/// (`acacia::render2d`) into `registry`.
pub fn register_authored_feature_constructors(registry: &mut RenderFeatureConstructorRegistry) {
    registry.register("acacia::render2d", |_settings, _context| {
        Ok(Box::new(RenderFeature2D::with_target("ldr")))
    });
}

fn register_sprite_render_prep(app: &mut App) {
    if app.world.get_resource::<RenderDrawRegistry2D>().is_none() {
        app.add_resource(RenderDrawRegistry2D::new());
    }
    register_lazy_init_system(app);
    register_view_uniform_system(app);
    register_atlas_upload_system(app);
    register_frame_prep_system(app);
}

#[cfg(feature = "lighting-2d")]
fn light2d_active(world: &acacia_ecs::World) -> bool {
    world
        .get_resource::<acacia_light2d::LightActive2D>()
        .is_some()
}

#[cfg(not(feature = "lighting-2d"))]
fn light2d_active(_world: &acacia_ecs::World) -> bool {
    false
}

fn insert_render2d_feature(pipeline: &mut RenderPipeline, light2d_active: bool) {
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
            Box::new(RenderFeature2D::with_target(target)),
        );
        return;
    }
    // A pure-2D pipeline hosting the shared post chain has no other producer of
    // the `hdr` slot tonemap consumes, so the painter pass fills it. With a 3D
    // pass producing `hdr` the sprites belong after tonemap, on `ldr`.
    if lit_target.is_none() {
        if let Some(tonemap_index) = pure_2d_post_chain_index(pipeline) {
            pipeline.insert_feature(tonemap_index, Box::new(RenderFeature2D::with_target("hdr")));
            return;
        }
    }
    if let Some(composite_index) = pipeline.feature_index("acacia::composite") {
        pipeline.insert_feature(
            composite_index,
            Box::new(RenderFeature2D::with_target(lit_target.unwrap_or("ldr"))),
        );
    } else {
        let feature = lit_target
            .map(RenderFeature2D::with_target)
            .unwrap_or_default();
        pipeline.add_feature(Box::new(feature));
    }
}

fn pure_2d_post_chain_index(pipeline: &RenderPipeline) -> Option<usize> {
    if pipeline.has_feature("acacia::opaque_unlit") || pipeline.has_feature("acacia::gbuffer") {
        return None;
    }
    pipeline.feature_index("acacia::tonemap")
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
        app.add_plugin(RenderPlugin2D);
    }

    #[test]
    fn plugin_registers_feature_when_pipeline_present() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(RenderPlugin2D);
        let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
        assert!(
            ids.contains(&"acacia::render2d"),
            "RenderPlugin2D failed to register acacia::render2d into RenderPipeline; \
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
    fn plugin_targets_ldr_before_composite_when_a_3d_pass_produces_hdr() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::opaque_unlit",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::tonemap",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::composite",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::ui_overlay",
        }));

        insert_render2d_feature(&mut pipeline, false);

        let info = pipeline.feature_info();
        let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
        assert_eq!(
            ids,
            vec![
                "acacia::opaque_unlit",
                "acacia::tonemap",
                "acacia::render2d",
                "acacia::composite",
                "acacia::ui_overlay"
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

        insert_render2d_feature(&mut pipeline, true);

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

        insert_render2d_feature(&mut pipeline, true);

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

    #[test]
    fn registers_exactly_the_render2d_catalog_feature() {
        use acacia_render::config::authored_feature_catalog;

        let mut registry = RenderFeatureConstructorRegistry::new();
        register_authored_feature_constructors(&mut registry);
        for descriptor in authored_feature_catalog() {
            let expected = descriptor.required_package == "acacia-rendering2d";
            assert_eq!(
                registry.contains(descriptor.feature_id),
                expected,
                "feature {} presence must match its acacia-rendering2d ownership",
                descriptor.feature_id
            );
        }
    }

    #[test]
    fn constructs_render2d_feature_from_empty_settings() {
        use acacia_render::config::RendererContext;

        let mut registry = RenderFeatureConstructorRegistry::new();
        register_authored_feature_constructors(&mut registry);
        let feature = registry
            .construct(
                "acacia::render2d",
                &acacia_binary::Table::new(),
                RendererContext::Renderer3D,
            )
            .expect("render2d constructs from empty settings");
        assert_eq!(feature.id(), "acacia::render2d");
    }
}
