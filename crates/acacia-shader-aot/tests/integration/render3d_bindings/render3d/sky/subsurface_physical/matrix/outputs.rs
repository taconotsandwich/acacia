use acacia_ecs::GlobalTransform3D;
use acacia_gpu::GpuDevice;
use acacia_material::PbrMaterial;
use acacia_render::camera::CameraRenderType;
use acacia_render::{CameraClearMode, CameraViewport};
use acacia_render3d::Camera3D;
use glam::Vec3;

use super::super::Frame;
use super::super::probe::Probe;
use super::scene::{self, Observation, SIZE, Scene};

fn region(a: &[[u8; 4]], b: &[[u8; 4]], left: usize, width: usize, label: &str) {
    assert_eq!(a.len(), b.len());
    assert_eq!(a.len(), (SIZE * SIZE * 2) as usize);
    let mut checked = 0;
    for y in 0..SIZE as usize {
        for x in left..left + width {
            let at = y * (SIZE * 2) as usize + x;
            assert_eq!(a[at], b[at], "{label} at{x},{y}");
            checked += 1;
        }
    }
    assert_eq!(checked, width * SIZE as usize);
}

fn observations(got: &[Observation], a: acacia_ecs::Entity, b: acacia_ecs::Entity, enabled: bool) {
    assert_eq!(got.len(), 2, "both cameras render");
    let first = got.iter().find(|o| o.camera == Some(a)).unwrap();
    let second = got.iter().find(|o| o.camera == Some(b)).unwrap();
    assert_eq!(first.split, enabled);
    assert_eq!(first.source, if enabled { "sss_hdr" } else { "hdr" });
    assert!(
        !second.split && second.source == "hdr",
        "ordinary camera retains its own normal pipeline"
    );
    assert!(got.iter().all(|o| !o.capture && !o.jitter));
}

fn ordinary_without_subsurface(gpu: &GpuDevice, samples: u32) {
    let mut scene = Scene::new(
        gpu,
        samples,
        1.0,
        SIZE,
        SIZE,
        PbrMaterial {
            base_color: [0.2, 0.4, 0.7, 1.0],
            metallic: 0.0,
            roughness: 1.0,
            ..Default::default()
        },
    );
    let mut first: Option<Vec<[u8; 4]>> = None;
    for mode in [CameraClearMode::SolidColor, CameraClearMode::DontClear] {
        scene
            .app
            .world
            .get_component_mut::<Camera3D>(scene.camera)
            .unwrap()
            .clear_mode = mode;
        let pixels = scene.render(gpu);
        let trace = scene.trace.take();
        assert_eq!(trace.len(), 1);
        assert_eq!(trace[0].camera, Some(scene.camera));
        assert!(!trace[0].split && trace[0].source == "hdr" && !trace[0].jitter);
        assert!(
            pixels
                .iter()
                .all(|p| p[3] == 255 && p[..3].iter().all(|&c| c > 5)),
            "lit ordinary full-coverage baseline {mode:?}"
        );
        if let Some(expected) = first.as_ref() {
            scene::exact(
                &pixels,
                expected,
                "ordinary default-DontClear redraw without SSS",
            );
        } else {
            first = Some(pixels);
        }
    }
    eprintln!(
        "SSS-independent ordinary DontClear samples{samples}:2Appframes/2outputs,exact lit redraw"
    );
}

pub(super) fn qualify(gpu: &GpuDevice) {
    for samples in [1, 4] {
        ordinary_without_subsurface(gpu, samples);
    }
    let probe = Probe::new(gpu);
    let mut rows = 0;
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            let mut material = scene::material();
            material.normal_texture = Some(scene::normal(SIZE));
            let mut scene = Scene::new(gpu, samples, scale, SIZE * 2, SIZE, material);
            // Keep the partial foreground and its ordinary background stable
            // from the first view: DontClear deliberately retains old depth.
            scene
                .app
                .world
                .get_component_mut::<GlobalTransform3D>(scene.mesh)
                .unwrap()
                .scale = Vec3::new(1.0, 1.0, 2.0);
            let a = scene.camera;
            scene
                .app
                .world
                .get_component_mut::<Camera3D>(a)
                .unwrap()
                .viewport = CameraViewport {
                x: 0.0,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            };
            scene.spawn(
                PbrMaterial {
                    base_color: [0.2, 0.4, 0.7, 1.0],
                    metallic: 0.0,
                    roughness: 1.0,
                    ..Default::default()
                },
                3,
                6.0,
            );
            let b = scene.app.world.spawn();
            let mut camera = scene
                .app
                .world
                .get_component::<Camera3D>(a)
                .unwrap()
                .clone();
            camera.viewport.x = 0.5;
            camera.culling_mask = 2;
            camera.priority = 1;
            camera.render_type = CameraRenderType::Overlay;
            scene.app.world.add_component(b, camera);
            scene
                .app
                .world
                .add_component(b, GlobalTransform3D::default());
            let capture = probe.install(&mut scene.app, gpu, scene.source_size);
            let isolated_a = scene.render(gpu);
            let trace_a = scene.trace.take();
            assert_eq!(trace_a.len(), 1);
            assert!(trace_a[0].split && trace_a[0].camera == Some(a));
            let frame_a = Frame::new(capture.read(&scene.app, gpu), scene.source_size);
            let changed = (0..scene.source_size as usize)
                .flat_map(|y| (0..scene.source_size as usize).map(move |x| (x, y)))
                .filter(|&(x, y)| !frame_a.preserves(x, y, 0))
                .count();
            assert!(
                changed >= scene.source_size as usize,
                "actual SSS response in isolated first output"
            );
            scene
                .app
                .world
                .get_component_mut::<Camera3D>(a)
                .unwrap()
                .render_type = CameraRenderType::Overlay;
            scene
                .app
                .world
                .get_component_mut::<Camera3D>(b)
                .unwrap()
                .render_type = CameraRenderType::Base;
            let isolated_b = scene.render(gpu);
            let trace_b = scene.trace.take();
            assert_eq!(trace_b.len(), 1);
            assert!(!trace_b[0].split && trace_b[0].camera == Some(b));
            assert!(
                isolated_b[16 * (SIZE * 2) as usize + 48][..3]
                    .iter()
                    .any(|&v| v > 5),
                "lit ordinary output"
            );
            scene
                .app
                .world
                .get_component_mut::<Camera3D>(a)
                .unwrap()
                .render_type = CameraRenderType::Base;
            let combined = scene.render(gpu);
            observations(&scene.trace.take(), a, b, true);
            region(
                &combined,
                &isolated_a,
                0,
                SIZE as usize,
                "isolated versus combined SSS",
            );
            region(
                &combined,
                &isolated_b,
                SIZE as usize,
                SIZE as usize,
                "isolated versus combined ordinary",
            );
            let repeated = scene.render(gpu);
            observations(&scene.trace.take(), a, b, true);
            scene::exact(&repeated, &combined, "non-TAA multicamera repeat");
            scene
                .app
                .world
                .get_component_mut::<Camera3D>(a)
                .unwrap()
                .priority = 2;
            let reversed = scene.render(gpu);
            observations(&scene.trace.take(), a, b, true);
            scene::exact(
                &reversed,
                &combined,
                "opposite camera order cannot leak output state",
            );
            {
                let camera = scene.app.world.get_component_mut::<Camera3D>(a).unwrap();
                camera.viewport.x = 0.5;
                camera.clear_mode = CameraClearMode::DontClear;
            }
            scene
                .app
                .world
                .get_component_mut::<Camera3D>(b)
                .unwrap()
                .viewport = CameraViewport::FULL;
            scene.set_sss(false);
            let no_diffusion = scene.render(gpu);
            observations(&scene.trace.take(), a, b, false);
            scene.set_sss(true);
            let retained = scene.render(gpu);
            observations(&scene.trace.take(), a, b, true);
            let frame = Frame::new(capture.read(&scene.app, gpu), scene.source_size);
            let n = scene.source_size as usize;
            let mut background = 0;
            let mut foreground = 0;
            for y in 0..n {
                for x in 0..n {
                    if frame.value(x, y, 7) == 0.0 {
                        for c in 0..4 {
                            assert_eq!(
                                frame.record(x, y, 16 + c),
                                frame.record(x, y, c),
                                "uncovered sharp sample must survive at{x},{y},c{c}"
                            );
                        }
                        if x < n / 8 || x >= n * 7 / 8 || y < n / 8 || y >= n * 7 / 8 {
                            assert_eq!(frame.header(x, y), 0, "ordinary background header");
                            assert!(
                                (frame.value(x, y, 24) - 5.0).abs() < 0.001,
                                "authored ordinary background world depth"
                            );
                            let normal = glam::DVec3::new(
                                frame.value(x, y, 12),
                                frame.value(x, y, 13),
                                frame.value(x, y, 14),
                            );
                            assert!(
                                (normal + glam::DVec3::Z).length() < 0.001,
                                "fresh ordinary background normal at{x},{y}:{normal:?}"
                            );
                            for (c, expected) in [0.2, 0.4, 0.7].into_iter().enumerate() {
                                assert!(
                                    (frame.value(x, y, 8 + c) - expected).abs() <= 1.0 / 255.0,
                                    "actual ordinary background albedo"
                                );
                            }
                            assert!(
                                (0..3).any(|c| frame.value(x, y, c) > 0.005),
                                "DontClear must contain the actual ordinary background"
                            );
                            background += 1;
                        }
                    } else {
                        foreground += 1;
                    }
                }
            }
            assert!(
                background >= n && foreground >= n,
                "measured uncovered and covered samples:background={background},foreground={foreground},n={n}"
            );
            let mut stable = 0;
            let mut modified = 0;
            for y in 0..SIZE as usize {
                for x in 0..(SIZE * 2) as usize {
                    let at = y * (SIZE * 2) as usize + x;
                    if x < SIZE as usize + 4
                        || x >= (SIZE * 2) as usize - 4
                        || y < 4
                        || y >= SIZE as usize - 4
                    {
                        assert_eq!(
                            retained[at], no_diffusion[at],
                            "DontClear/partial-view background at{x},{y}"
                        );
                        stable += 1;
                    } else {
                        modified += usize::from(retained[at] != no_diffusion[at]);
                    }
                }
            }
            assert!(
                stable > SIZE as usize && modified >= 4,
                "positive interior diffusion and retained background"
            );
            let last = scene.render(gpu);
            observations(&scene.trace.take(), a, b, true);
            scene::exact(&last, &retained, "DontClear non-TAA repeat");
            rows += 1;
            eprintln!(
                "SSS outputs row{rows}: samples{samples},scale{scale},8Appframes/14camera_outputs,ordinary_and_sss_isolated=true,uncovered={background},covered={foreground},stable_background={stable},diffused_interior={modified}"
            );
        }
    }
    assert_eq!(rows, 4);
    eprintln!(
        "SSS output matrix completed4rows/32Appframes/56camera_outputs plus ordinary no-SSS baseline4Appframes/4outputs"
    );
}
