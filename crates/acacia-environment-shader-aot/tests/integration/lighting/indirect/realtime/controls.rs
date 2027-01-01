use super::*;
use acacia_ecs::{Active, World};
use acacia_render::camera::{CameraRenderType, CurrentRenderCameraOutput};
use acacia_render::{AcaciaRenderFeature, AcaciaRenderer, FrameTarget, RenderingPath, engine::RhiRenderGraph};
use acacia_render3d::{Camera3D, DrawIndexedIndirectArgs};
use acacia_rhi::{TextureFormat, TextureFormatFeatures, TextureUsages};

pub(super) struct CaptureError;

impl AcaciaRenderFeature for CaptureError {
    fn id(&self) -> &'static str {
        "test::li26_capture_error"
    }

    fn name(&self) -> &str {
        "Reflection capture error control"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if world
                .get_resource::<CurrentRenderCameraOutput>()
                .is_some_and(|output| output.capture)
            {
                graph.add_pass("li26_capture_error", |builder| {
                    builder.write_color("li26_capture_orphan", TextureFormat::Rgba8Unorm);
                });
            }
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for CaptureError {}

pub(super) fn assert_capture_orphan_error(error: &acacia_render::FrameTargetError, context: &str) {
    use std::error::Error as _;

    assert!(
        matches!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<acacia_render::RenderGraphExecuteError>()),
            Some(acacia_render::RenderGraphExecuteError::Graph(graph_error))
                if matches!(
                    graph_error.as_ref(),
                    acacia_render::RenderGraphError::OrphanWriter { pass, resource }
                        if pass == "li26_capture_error" && resource == "li26_capture_orphan"
                )
        ),
        "{context}: {error}"
    );
}

#[test]
fn capture_error_feature_fails_compile_recoverably_only_during_capture() {
    for capture in [false, true] {
        let mut world = World::new();
        world.insert_resource(CurrentRenderCameraOutput {
            clear_mode: acacia_render::camera::CameraClearMode::SolidColor,
            clears_color: true,
            clears_depth: true,
            draws_sky: false,
            environment_effects: acacia_render::EnvironmentEffects::ALL,
            pre_exposure: 1.0,
            capture,
            motion_vectors: false,
            jitters: false,
        });
        let mut graph = RhiRenderGraph::new(8, 8);
        graph.add_pass("ordinary", |builder| {
            builder.write_color("hdr", TextureFormat::Rgba8Unorm);
        });
        graph.set_output("hdr");
        acacia_render::engine::run_feature_passes(&CaptureError, &mut graph, &world);
        if capture {
            assert!(matches!(graph.compile(),
                Err(acacia_render::RenderGraphError::OrphanWriter { pass, resource })
                    if pass == "li26_capture_error" && resource == "li26_capture_orphan"));
        } else {
            assert!(graph.compile().is_ok());
        }
    }
}

fn indirect_args(scene: &mut LitScene) -> Vec<DrawIndexedIndirectArgs> {
    scene
        .world_mut()
        .resource::<acacia_material::OpaqueBatches>()
        .indirect_templates()
        .to_vec()
}

fn fallback_material() -> PbrMaterial {
    PbrMaterial::default()
        .with_base_color(acacia_core::Color::BLACK)
        .with_metallic(1.0)
        .with_roughness(0.05)
        .with_emissive_color([0.0, 1.0, 0.0])
        .with_emissive_strength(16.0)
}

fn camera_type(scene: &mut LitScene, entity: Entity, render_type: CameraRenderType) {
    scene
        .world_mut()
        .get_component_mut::<Camera3D>(entity)
        .unwrap()
        .set_render_type(render_type);
}

fn reflective_receiver(scene: &mut LitScene, camera: Entity) {
    camera_type(scene, camera, CameraRenderType::Base);
    scene.paint(PbrMaterial::default().with_metallic(1.0).with_roughness(0.05));
}

fn check_default_restoration(gpu: &GpuDevice, check_indirect: bool) {
    if check_indirect && !gpu.supports_multi_draw_indirect() {
        eprintln!("retained-default indirect control: capability unavailable");
        return;
    }
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = runtime_scene(gpu, &shaders, config);
        scene.paint(fallback_material());
        let mut cameras = Vec::new();
        scene
            .world_mut()
            .query_each::<(Entity, &Camera3D), Active, ()>(|(entity, _)| {
                cameras.push(entity);
            });
        assert_eq!(cameras.len(), 1);
        let camera = cameras[0];
        scene
            .world_mut()
            .get_component_mut::<Camera3D>(camera)
            .unwrap()
            .set_render_type(CameraRenderType::Overlay);
        let authored = scene.world_mut().get_component::<Camera3D>(camera).unwrap().clone();
        let baseline = center(&mut scene);
        scene.world_mut().resource::<FrameTarget>().render_result().unwrap();
        assert!(
            baseline.y > 1.0 && baseline.x < 0.01 && baseline.z < 0.01,
            "{config}: retained uploaded-view positive control: {baseline:?}"
        );
        let expected_args = indirect_args(&mut scene);
        if check_indirect {
            assert!(!expected_args.is_empty(), "{config}: default indirect positive control");
        }
        let material = emitter(
            &mut scene,
            Vec3::Z * 6.0,
            Quat::IDENTITY,
            Vec3::new(4.0, 4.0, 0.1),
            Vec3::Z,
        );
        let mut emitters = Vec::new();
        scene
            .world_mut()
            .query_each::<(Entity, &MeshRenderer), Active, ()>(|(entity, renderer)| {
                if renderer.material() == material.into() {
                    emitters.push(entity);
                }
            });
        assert_eq!(emitters.len(), 1);
        scene
            .world_mut()
            .get_component_mut::<MeshRenderer>(emitters[0])
            .unwrap()
            .set_shadow_casting_mode(acacia_core::ShadowCastingMode::Off);
        let entity = probe(&mut scene, ReflectionProbeUpdate::OnDemand, false);
        assert!(acacia_light3d::engine::request_reflection_probe_capture(
            scene.world_mut(),
            entity
        ));
        let captured = center(&mut scene);
        let captured_args = indirect_args(&mut scene);
        scene.world_mut().resource::<FrameTarget>().render_result().unwrap();
        // No second request: this receiver must observe the cube published by
        // the capture whose fallback pixels and arguments were saved above.
        reflective_receiver(&mut scene, camera);
        let published = center(&mut scene);
        scene.world_mut().resource::<FrameTarget>().render_result().unwrap();
        assert!(
            published.z > 1.0 && published.x < 0.01 && published.y < 0.01,
            "{config}: completed actual capture/filter/copy publication: {published:?}"
        );
        camera_type(&mut scene, camera, CameraRenderType::Overlay);
        scene.paint(fallback_material());
        if check_indirect {
            assert_eq!(
                captured_args, expected_args,
                "{config}: six capture faces must restore default indirect arguments"
            );
        } else {
            unchanged(
                captured,
                baseline,
                &format!("{config}: capture restores retained default draws"),
            );
        }
        let actual = scene.world_mut().get_component::<Camera3D>(camera).unwrap();
        assert_eq!(actual.render_type(), authored.render_type());
        assert_eq!(actual.culling_mask(), authored.culling_mask());
        assert_eq!(actual.target_texture(), authored.target_texture());
        assert_eq!(actual.projection_matrix(), authored.projection_matrix());
        drop(actual);
        unchanged(
            center(&mut scene),
            baseline,
            "retained fallback after publication control",
        );
        repaint(&mut scene, material, Vec3::X);

        scene
            .world_mut()
            .resource_mut::<AcaciaRenderer>()
            .add_feature(Box::new(CaptureError));
        assert!(acacia_light3d::engine::request_reflection_probe_capture(
            scene.world_mut(),
            entity
        ));
        let failed_capture = center(&mut scene);
        let error = scene.world_mut().resource::<FrameTarget>().render_result().unwrap_err();
        assert_capture_orphan_error(&error, &format!("{config}: reached capture graph error"));
        if check_indirect {
            assert_eq!(
                indirect_args(&mut scene),
                expected_args,
                "{config}: capture error must restore default indirect arguments"
            );
        } else {
            unchanged(
                failed_capture,
                baseline,
                &format!("{config}: capture error restores retained default draws"),
            );
        }
        reflective_receiver(&mut scene, camera);
        unchanged(
            center(&mut scene),
            published,
            "capture error keeps the prior complete blue cube",
        );
        let retry_error = scene.world_mut().resource::<FrameTarget>().render_result().unwrap_err();
        assert_capture_orphan_error(&retry_error, "capture retry");
        assert!(
            scene
                .world_mut()
                .resource_mut::<AcaciaRenderer>()
                .remove_feature("test::li26_capture_error")
        );
        camera_type(&mut scene, camera, CameraRenderType::Overlay);
        scene.paint(fallback_material());
        unchanged(
            center(&mut scene),
            baseline,
            "ordinary fallback following capture error",
        );
        scene.world_mut().resource::<FrameTarget>().render_result().unwrap();
    }
}

#[test]
fn realtime_capture_preserves_retained_default_draws() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        acacia_shader_test_support::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_default_restoration(&gpu, false);
    }
}

#[test]
fn realtime_capture_preserves_retained_default_indirect_arguments() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        acacia_shader_test_support::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_default_restoration(&gpu, true);
    }
}

fn supports_scene_hdr(gpu: &GpuDevice, format: TextureFormat) -> bool {
    gpu.texture_format_capabilities(format).is_some_and(|caps| {
        caps.allowed_usages.contains(
            TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_SRC
                | TextureUsages::COPY_DST,
        ) && caps
            .features
            .contains(TextureFormatFeatures::FILTERABLE | TextureFormatFeatures::BLENDABLE)
    })
}

fn check_hdr_formats(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    let mut completed = 0;
    for format in [
        TextureFormat::Rgba16Float,
        TextureFormat::Rgba32Float,
        TextureFormat::Rg11b10Ufloat,
    ] {
        if !supports_scene_hdr(gpu, format) {
            eprintln!("realtime HDR control {format:?}: ordinary scene capabilities unavailable");
            continue;
        }
        for path in [RenderingPath::Forward, RenderingPath::Deferred] {
            let config = Config {
                path,
                samples: 1,
                scale: 1.0,
                clustered: true,
            };
            let mut scene = LitScene::with_hdr_format(gpu, &shaders, config, format);
            scene.world_mut().insert_resource(sky(gpu, Vec3::ZERO));
            scene.world_mut().register_component::<RenderLayers>("RenderLayers");
            scene.orient_receiver(Quat::IDENTITY, 1);
            scene.paint(PbrMaterial::default().with_metallic(1.0).with_roughness(0.05));
            let baked = packed_probes(&mut scene, vec![solid(Vec3::Z * 16.0)], false);
            let positive = center(&mut scene);
            scene.world_mut().resource::<FrameTarget>().render_result().unwrap();
            assert!(
                positive.z > 2.0,
                "{format:?}/{path:?}: ordinary HDR baked-positive: {positive:?}"
            );
            scene.despawn(baked[0].entity);
            assert!(
                center(&mut scene).max_element() < 0.0001,
                "{format:?}/{path:?}: removed-baked control"
            );
            emitter(
                &mut scene,
                Vec3::Z * 6.0,
                Quat::IDENTITY,
                Vec3::new(4.0, 4.0, 0.1),
                Vec3::Z,
            );
            let entity = probe(&mut scene, ReflectionProbeUpdate::OnDemand, false);
            assert!(acacia_light3d::engine::request_reflection_probe_capture(
                scene.world_mut(),
                entity
            ));
            let captured = center(&mut scene);
            scene.world_mut().resource::<FrameTarget>().render_result().unwrap();
            assert!(
                captured.z > 1.0 && captured.x < 0.01 && captured.y < 0.01,
                "{format:?}/{path:?}: actual HDR face copy/filter/publication: {captured:?}"
            );
            scene.despawn(entity);
            assert!(
                center(&mut scene).max_element() < 0.0001,
                "{format:?}/{path:?}: removed runtime control"
            );
            completed += 1;
        }
    }
    assert!(
        completed >= 2,
        "at least the baseline HDR format must complete both paths"
    );
}

#[test]
fn realtime_capture_converts_supported_scene_hdr_formats() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        acacia_shader_test_support::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_hdr_formats(&gpu);
    }
}

mod gpu_driven;
mod hdr_copy;
