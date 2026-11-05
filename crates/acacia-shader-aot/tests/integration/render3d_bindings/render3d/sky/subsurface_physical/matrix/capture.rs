use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{
    GpuDevice, RenderTextureFormat, RenderTextureRegistry, TexturePool, TextureStore,
};
use acacia_render::{
    CameraSourceKind, CameraViewport, FrameRenderViews, PlannedRenderView, RenderOutputDescriptor,
    RenderPipeline, drive_render_pipeline,
};
use acacia_render3d::{Camera3D, current_render_view_from_camera3d};
use half::f16;

use super::super::Frame;
use super::super::probe::Probe;
use super::scene::{self, SIZE, Scene};

fn output(scene: &mut Scene, gpu: &GpuDevice, target: u64) {
    let camera = scene
        .app
        .world
        .get_component::<Camera3D>(scene.camera)
        .unwrap()
        .clone();
    let transform = *scene
        .app
        .world
        .get_component::<GlobalTransform3D>(scene.camera)
        .unwrap();
    let exposure =
        acacia_render3d::camera3d_exposure(&scene.app.world, scene.camera, &camera).pre_exposure;
    let view = current_render_view_from_camera3d(scene.camera, &camera, &transform);
    let descriptor = RenderOutputDescriptor {
        camera_entity: Some(scene.camera),
        kind: Some(CameraSourceKind::Camera3D),
        view: Some(view),
        pre_exposure: exposure,
        target_texture: Some(target),
        capture: true,
        viewport: CameraViewport {
            x: 0.25,
            y: 0.0,
            width: 0.75,
            height: 1.0,
        },
        culling_mask: camera.culling_mask,
        ..Default::default()
    };
    scene.trace.clear();
    drive_render_pipeline(
        &mut scene.app.world,
        |world| {
            world.insert_resource(FrameRenderViews(vec![PlannedRenderView {
                camera_entity: descriptor.camera_entity,
                inverse_view_projection: view.unjittered_view_projection.inverse(),
                clip_margin: glam::Vec2::ZERO,
                zones: descriptor
                    .zone_point
                    .map(|point| acacia_render::CurrentRenderZones {
                        point,
                        layers: descriptor.zone_layers,
                    }),
                environment_effects: descriptor.environment_effects,
                capture: descriptor.capture,
            }]));
            let environment = world
                .get_resource::<acacia_render3d::EnvironmentPasses>()
                .map(|passes| passes.0.clone());
            if let Some(environment) = environment {
                environment.prepare_frame(world)?;
            }
            Ok(descriptor)
        },
        |world, frame, descriptor| {
            frame.render_output(world, descriptor);
        },
    );
    gpu.poll_wait().unwrap();
    scene
        .target
        .render_result()
        .expect("canonical capture submission must succeed");
    let trace = scene.trace.take();
    assert_eq!(trace.len(), 1);
    assert!(trace[0].capture && !trace[0].jitter && trace[0].split && trace[0].source == "sss_hdr");
}

pub(super) fn qualify(gpu: &GpuDevice) {
    let probe = Probe::new(gpu);
    let mut rows = 0;
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let mut material = scene::material();
            material.normal_texture = Some(scene::normal(SIZE));
            let mut scene = Scene::new(gpu, samples, scale, SIZE, SIZE, material);
            let main_capture = probe.install(&mut scene.app, gpu, scene.source_size);
            let before = scene.render(gpu);
            let trace = scene.trace.take();
            assert_eq!(trace.len(), 1);
            assert!(trace[0].split && !trace[0].capture && !trace[0].jitter);
            let main_frame = Frame::new(main_capture.read(&scene.app, gpu), scene.source_size);
            let target = scene
                .app
                .world
                .resource_mut::<RenderTextureRegistry>()
                .create(32, 24, RenderTextureFormat::RGBA16Float)
                .unwrap();
            let texture =
                crate::capture_outputs::initialize_capture(&mut scene.app.world, gpu, target);
            {
                let pipeline = scene.app.world.resource_mut::<RenderPipeline>();
                assert!(pipeline.remove_feature("test::subsurface_physical_probe"));
                pipeline.add_feature(Box::new(crate::mixed_camera_jobs::jitter::ResolveFeature));
            }
            let jittered_target = scene.render(gpu);
            let temporal = scene.trace.take();
            assert_eq!(temporal.len(), 1);
            assert!(
                temporal[0].jitter && !temporal[0].capture,
                "positive ordinary-output temporal-jitter control"
            );
            let capture = probe.install(&mut scene.app, gpu, 24);
            let mut previous: Option<Vec<[u16; 4]>> = None;
            let mut copied = 0;
            let mut outside = 0;
            let mut diffused = 0;
            for repeat in 0..2 {
                let refreshed =
                    crate::capture_outputs::initialize_capture(&mut scene.app.world, gpu, target);
                assert_eq!(refreshed, texture);
                output(&mut scene, gpu, target.to_bits());
                let frame = Frame::new(capture.read(&scene.app, gpu), 24);
                let pixels = {
                    let textures = scene.app.world.resource::<TextureStore>();
                    crate::capture_outputs::read_hdr(
                        gpu,
                        textures.texture(texture).unwrap(),
                        32,
                        24,
                    )
                };
                assert_eq!(pixels.len(), 32 * 24);
                if let Some(previous) = &previous {
                    assert!(
                        pixels.iter().zip(previous).all(|(a, b)| a == b),
                        "repeated still capture must preserve every raw half"
                    );
                }
                for y in 0..24 {
                    for x in 0..32 {
                        let pixel = pixels[y * 32 + x];
                        if x < 8 {
                            assert_eq!(
                                pixel, [0; 4],
                                "capture preserves pixels outside its viewport"
                            );
                            outside += 1;
                        } else {
                            for (c, half) in pixel.into_iter().enumerate() {
                                assert_eq!(
                                    half,
                                    f16::from_f64(frame.value(x - 8, y, 16 + c)).to_bits(),
                                    "capture must copy published diffusion at{x},{y},c{c}"
                                );
                            }
                            copied += 1;
                            diffused += usize::from(!frame.preserves(x - 8, y, 0));
                        }
                    }
                }
                assert_eq!(
                    scene.app.world.resource::<TexturePool>().in_use_count(),
                    0,
                    "capture releases its scene-color retention"
                );
                scene::exact(
                    &scene.pixels(gpu),
                    &jittered_target,
                    "capture does not modify the post-jitter game-view target",
                );
                previous = Some(pixels);
                eprintln!(
                    "SSS still capture samples{samples},scale{scale},repeat{repeat}: viewport24x24,source={}x{},jitter=0,published=sss_hdr",
                    frame.size, frame.size
                );
            }
            assert_eq!(copied, 2 * 24 * 24);
            assert_eq!(outside, 2 * 8 * 24);
            assert!(diffused >= 24, "actual diffused capture content");
            {
                let pipeline = scene.app.world.resource_mut::<RenderPipeline>();
                assert!(pipeline.remove_feature("test::resolve"));
                assert!(pipeline.remove_feature("test::subsurface_physical_probe"));
            }
            let restored_capture = probe.install(&mut scene.app, gpu, scene.source_size);
            let restored = scene.render(gpu);
            scene::exact(
                &restored,
                &before,
                "capture history cannot alter restored non-TAA main view",
            );
            let restored_frame =
                Frame::new(restored_capture.read(&scene.app, gpu), scene.source_size);
            for y in 0..scene.source_size as usize {
                for x in 0..scene.source_size as usize {
                    for record in 16..20 {
                        assert_eq!(
                            restored_frame.record(x, y, record),
                            main_frame.record(x, y, record),
                            "raw main view stable after capture at{x},{y},record{record}"
                        );
                    }
                }
            }
            rows += 1;
            eprintln!(
                "SSS capture row{rows}: samples{samples},scale{scale},3Appframes+2capture_outputs,copied={copied},outside={outside},diffused={diffused}"
            );
        }
    }
    assert_eq!(rows, 4);
    eprintln!("SSS capture matrix completed4rows/12Appframes/8capture_outputs");
}
