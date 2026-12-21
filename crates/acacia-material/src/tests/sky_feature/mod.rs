use super::*;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::NativeRenderFeature;

#[test]
fn sky_feature_requires_hdr_and_depth() {
    let feature = AcaciaSkyFeature::default();
    let requires = feature.requires();
    assert!(requires.contains(&PipelineSlot::Color("hdr".into())));
    assert!(requires.contains(&PipelineSlot::Depth("depth".into())));
}

#[test]
fn sky_feature_produces_hdr() {
    let feature = AcaciaSkyFeature::default();
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Color("hdr".into())));
}

#[test]
fn sky_feature_id_and_name() {
    let feature = AcaciaSkyFeature::default();
    assert_eq!(feature.id(), "acacia::sky");
    assert_eq!(feature.name(), "Sky");
}

#[test]
fn pipeline_validates_with_skybox() {
    let mut pipeline = acacia_render::AcaciaRenderer::new();
    pipeline.add_feature(Box::new(crate::pbr_features::AcaciaGBufferFeature));
    pipeline.add_feature(Box::new(crate::pbr_features::AcaciaDeferredLightingFeature));
    pipeline.add_feature(Box::new(crate::features::AcaciaOpaqueFeature));
    pipeline.add_feature(Box::new(AcaciaSkyFeature::default()));
    pipeline.add_feature(Box::new(acacia_post::AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
    assert!(pipeline.validate().is_ok());
}

#[test]
fn frame_graph_compiles_with_skybox() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let mut world = World::new();
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: acacia_render::camera::CameraClearMode::Sky,
        clears_color: true,
        clears_depth: true,
        draws_sky: true,
        environment_effects: acacia_render::EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        capture: false,
        motion_vectors: false,
        jitters: false,
    });

    acacia_render::engine::run_feature_passes(&crate::features::AcaciaOpaqueFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaSkyFeature::default(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&acacia_post::AcaciaTonemapFeature::new(), &mut graph, &world);

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&acacia_post::AcaciaCompositeFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile with skybox");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(names, vec!["unlit_forward", "sky", "tonemap", "composite"]);
}

#[test]
fn skybox_depth_test_keeps_geometry_in_front() {
    let state = skybox_depth_stencil(acacia_rhi::TextureFormat::Depth32Float);
    assert_eq!(state.depth_compare, Some(acacia_core::CompareFunction::LessEqual));
    assert_eq!(state.depth_write_enabled, Some(false));
}

#[test]
fn skybox_params_layout() {
    assert_eq!(std::mem::size_of::<SkyboxParams>(), 16);
    assert_eq!(std::mem::align_of::<SkyboxParams>(), 4);
}

#[test]
fn skybox_pipeline_uses_supported_sample_count() {
    let settings = RenderTargetSettings {
        sample_count: 4,
        ..Default::default()
    };
    assert_eq!(skybox_multisample_state(&settings).count, 4);
}

#[test]
fn authored_sky_quality_has_matching_defaults_and_rejects_invalid_settings() {
    use acacia_binary::{Table, Value};
    let schema = std::sync::Arc::new(AcaciaSkyFeature::default().settings_schema());
    let applied = |settings: Table| {
        let block = acacia_render::config::settings::settings_block(&schema, &settings)?;
        let mut sky = AcaciaSkyFeature {
            aerial_slices: 1,
            environment_update: SkyEnvironmentUpdate::EveryFrame,
            clouds_quality: CloudQuality::Low,
        };
        sky.apply_settings(&block).map(|()| sky)
    };
    assert_eq!(applied(Table::new()).unwrap(), AcaciaSkyFeature::default());
    let settings = Table::from([
        ("aerial_slices".into(), Value::Integer(64)),
        ("environment_update".into(), Value::Integer(1)),
        ("clouds_quality".into(), Value::Integer(3)),
    ]);
    assert_eq!(
        applied(settings).unwrap(),
        AcaciaSkyFeature {
            aerial_slices: 64,
            environment_update: SkyEnvironmentUpdate::EveryFrame,
            clouds_quality: CloudQuality::High,
        }
    );
    for (key, value) in [
        ("aerial_slices", Value::Integer(0)),
        ("aerial_slices", Value::Integer(129)),
        ("aerial_slices", Value::Float(32.0)),
        ("environment_update", Value::Integer(2)),
        ("clouds_quality", Value::Integer(4)),
        ("luminance", Value::Float(1.0)),
    ] {
        assert!(applied(Table::from([(key.into(), value)])).is_err(), "{key}");
    }
}

#[test]
fn disabled_sky_is_absent_from_the_camera_graph() {
    use acacia_render::EnvironmentEffects;
    for mask in [
        EnvironmentEffects::ALL,
        EnvironmentEffects::NONE,
        EnvironmentEffects::FOG,
    ] {
        let mut world = World::new();
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: acacia_render::camera::CameraClearMode::Sky,
            clears_color: true,
            clears_depth: true,
            draws_sky: true,
            environment_effects: mask,
            pre_exposure: 1.0,
            capture: false,
            motion_vectors: false,
            jitters: false,
        });
        let mut graph = RhiRenderGraph::new(32, 32);
        acacia_render::engine::run_feature_passes(&crate::features::AcaciaOpaqueFeature, &mut graph, &world);
        let before = graph.pass_count();
        acacia_render::engine::run_feature_passes(&AcaciaSkyFeature::default(), &mut graph, &world);
        assert_eq!(
            graph.pass_count(),
            before + usize::from(mask.contains(EnvironmentEffects::SKY))
        );
    }
}

/// Environment passes that only mark where the sky feature built them,
/// drawing the view's sky, and the view pass it reads, when `sky` is set.
struct ProbePasses {
    sky: bool,
}

impl acacia_render3d::EnvironmentPassBuilder for ProbePasses {
    fn prepare_frame(&self, _world: &mut World) -> Result<(), acacia_render3d::EnvironmentPrepareError> {
        Ok(())
    }

    /// Names its pass after the update it was given.
    fn build_frame(&self, graph: &mut RhiRenderGraph, _world: &World, update: SkyEnvironmentUpdate) {
        let name = match update {
            SkyEnvironmentUpdate::OnChange => "environment_probe",
            SkyEnvironmentUpdate::EveryFrame => "environment_probe_every_frame",
        };
        graph.import_texture("environment_probe_target", GpuTextureId::PLACEHOLDER);
        graph.add_pass(name, |b| {
            b.write_to("environment_probe_target");
            b.set_execute(|_, _| {});
        });
    }

    fn build_clouds(&self, _graph: &mut RhiRenderGraph, _world: &World, _quality: CloudQuality) {}

    fn composite_clouds(&self, _graph: &mut RhiRenderGraph, _world: &World) {}

    fn build_aerial(&self, _graph: &mut RhiRenderGraph, _world: &World, _slices: u32) -> bool {
        false
    }

    fn build_view(&self, graph: &mut RhiRenderGraph, _world: &World) {
        if !self.sky {
            return;
        }
        graph.add_pass("environment_view_probe", |b| {
            b.write_color_fixed(
                "environment_view_probe_target",
                acacia_rhi::TextureFormat::Rgba16Float,
                4,
                4,
            );
            b.set_execute(|_, _| {});
        });
    }

    fn build_sky(&self, graph: &mut RhiRenderGraph, _world: &World) -> bool {
        if self.sky {
            graph.add_pass("sky", |b| {
                b.read("environment_view_probe_target");
                b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
                b.set_execute(|_, _| {});
            });
        }
        self.sky
    }
}

fn probe_passes(sky: bool) -> acacia_render3d::EnvironmentPasses {
    acacia_render3d::EnvironmentPasses(std::sync::Arc::new(ProbePasses { sky }))
}

#[test]
fn sky_feature_builds_the_environment_frame_passes() {
    let mut world = World::new();
    let mut graph = RhiRenderGraph::frame_scoped(32, 32);
    acacia_render::engine::run_feature_frame_passes(&AcaciaSkyFeature::default(), &mut graph, &world);
    assert_eq!(graph.pass_count(), 0);

    world.insert_resource(probe_passes(false));
    acacia_render::engine::run_feature_frame_passes(&AcaciaSkyFeature::default(), &mut graph, &world);
    assert_eq!(acacia_render::debug::pass_names(&graph), vec!["environment_probe"]);
}

/// The environment is told when the pipeline wants its lighting captured
/// again.
#[test]
fn sky_feature_hands_the_environment_its_update() {
    let mut world = World::new();
    world.insert_resource(probe_passes(false));
    for (environment_update, expected) in [
        (SkyEnvironmentUpdate::OnChange, "environment_probe"),
        (SkyEnvironmentUpdate::EveryFrame, "environment_probe_every_frame"),
    ] {
        let mut graph = RhiRenderGraph::frame_scoped(32, 32);
        acacia_render::engine::run_feature_frame_passes(
            &AcaciaSkyFeature {
                environment_update,
                ..AcaciaSkyFeature::default()
            },
            &mut graph,
            &world,
        );
        assert_eq!(acacia_render::debug::pass_names(&graph), vec![expected]);
    }
}

/// The environment builds its passes into the graph of each view that draws
/// the sky, before the sky itself, and into no other.
#[test]
fn sky_feature_builds_the_environment_view_passes() {
    use acacia_render::EnvironmentEffects;

    for (draws_sky, environment_effects, expected) in [
        (
            true,
            EnvironmentEffects::ALL,
            vec!["unlit_forward", "environment_view_probe", "sky"],
        ),
        (false, EnvironmentEffects::ALL, vec!["unlit_forward"]),
        (true, EnvironmentEffects::FOG, vec!["unlit_forward"]),
    ] {
        let mut world = World::new();
        world.insert_resource(probe_passes(true));
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: acacia_render::camera::CameraClearMode::Sky,
            clears_color: true,
            clears_depth: true,
            draws_sky,
            environment_effects,
            pre_exposure: 1.0,
            capture: false,
            motion_vectors: false,
            jitters: false,
        });
        let mut graph = RhiRenderGraph::new(32, 32);
        acacia_render::engine::run_feature_passes(&crate::features::AcaciaOpaqueFeature, &mut graph, &world);
        acacia_render::engine::run_feature_passes(&AcaciaSkyFeature::default(), &mut graph, &world);
        assert_eq!(
            acacia_render::debug::pass_names(&graph),
            expected,
            "draws_sky {draws_sky}, effects {environment_effects:?}"
        );
    }
}

/// The view draws the environment's sky in place of the cubemap when the
/// environment draws one, and the cubemap otherwise: one `sky` pass either
/// way, in a graph that compiles.
#[test]
fn sky_feature_draws_the_environment_sky_in_place_of_the_cubemap() {
    for (environment_sky, expected) in [
        (true, vec!["unlit_forward", "environment_view_probe", "sky"]),
        (false, vec!["unlit_forward", "sky"]),
    ] {
        let mut world = World::new();
        world.insert_resource(probe_passes(environment_sky));
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: acacia_render::camera::CameraClearMode::Sky,
            clears_color: true,
            clears_depth: true,
            draws_sky: true,
            environment_effects: acacia_render::EnvironmentEffects::ALL,
            pre_exposure: 1.0,
            capture: false,
            motion_vectors: false,
            jitters: false,
        });
        let mut graph = RhiRenderGraph::new(32, 32);
        acacia_render::engine::run_feature_passes(&crate::features::AcaciaOpaqueFeature, &mut graph, &world);
        acacia_render::engine::run_feature_passes(&AcaciaSkyFeature::default(), &mut graph, &world);
        assert_eq!(
            acacia_render::debug::pass_names(&graph),
            expected,
            "environment sky {environment_sky}"
        );
        graph.set_output("hdr");
        let compiled = graph.compile().expect("the view graph compiles");
        assert_eq!(
            compiled_pass_names(&graph, &compiled),
            expected,
            "environment sky {environment_sky}"
        );
    }
}
