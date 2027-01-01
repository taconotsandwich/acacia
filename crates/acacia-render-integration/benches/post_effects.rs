//! What each post-processing effect costs the GPU at 1920x1080, each in the
//! same frame: the time of the passes the effect adds to it, and the whole
//! frame without an effect and with a usual set of them.

use acacia_core::engine::ToGlam;
use std::f32::consts::PI;
use std::ops::RangeInclusive;
use std::time::Duration;

use acacia_app::App;
use acacia_benchmark_support::criterion_parameterized_cases;
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_light3d::DirectionalLight3D;
use acacia_material::{AdvancedRenderingConfig, AdvancedRenderingPlugin};
use acacia_post::{
    AcaciaBloomFeature, AcaciaColorGradingFeature, AcaciaDepthOfFieldFeature, AcaciaMotionBlurFeature,
    AcaciaTemporalAntiAliasingFeature, AcaciaVolumetricFeature,
};
use acacia_render::camera::ExposureMode;
use acacia_render::{AcaciaRenderer, CameraRenderOverrides};
use acacia_render3d::{Camera3D, VolumetricMedium};
use criterion::{Criterion, SamplingMode, criterion_group};
use glam::{Quat, Vec3};

mod frame_device;
mod frame_room;
#[path = "../../acacia-shader-test-support/src/fixtures/lighting.rs"]
mod lighting;
#[allow(dead_code, reason = "the scenes serve several benchmarks, and each draws its own")]
mod render_pass_scenes;
#[path = "../../acacia-shader-test-support/src/fixtures/uniform_sky.rs"]
mod uniform_sky;

use frame_room::Picture;
use render_pass_scenes as scenes;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Effect {
    Bloom,
    TemporalAntiAliasing,
    AmbientOcclusion,
    Reflections,
    DepthOfField,
    MotionBlur,
    ExposureMeter,
    VolumetricFog,
    ColorGrading,
}

use Effect::{
    AmbientOcclusion, Bloom, ColorGrading, DepthOfField, ExposureMeter, MotionBlur, Reflections, TemporalAntiAliasing,
    VolumetricFog,
};

const USUAL: [Effect; 5] = [
    TemporalAntiAliasing,
    AmbientOcclusion,
    ExposureMeter,
    Bloom,
    ColorGrading,
];

impl Effect {
    /// The passes that draw the effect. The frame has none of them without it,
    /// but for `tonemap`.
    fn passes(self) -> &'static [&'static str] {
        match self {
            Bloom => &["bloom_prefilter", "bloom_blur_x", "bloom_blur", "bloom_combine"],
            TemporalAntiAliasing => &["temporal_resolve"],
            AmbientOcclusion => &["depth_copy", "ssao", "ssao_temporal", "ssao_blur"],
            Reflections => &["depth_copy", "ssr_hiz", "ssr", "ssr_temporal", "ssr_scene_history"],
            DepthOfField => &["dof_setup", "dof_gather", "dof_composite"],
            MotionBlur => &["motion_blur_tiles", "motion_blur_neighbours", "motion_blur_color"],
            ExposureMeter => &["exposure_histogram"],
            VolumetricFog => &[
                "volumetric_cluster_params",
                "volumetric_scatter",
                "volumetric_integrate",
                "atmosphere_apply_transmittance",
                "atmosphere_apply",
            ],
            ColorGrading => &["tonemap", "color_grading"],
        }
    }

    /// The share of the picture the effect changes, and the light it adds, in
    /// steps of 255.
    fn change(self) -> (RangeInclusive<f64>, RangeInclusive<f64>) {
        match self {
            Bloom => (0.002..=0.2, 0.05..=20.0),
            TemporalAntiAliasing => (0.003..=0.2, -5.0..=5.0),
            AmbientOcclusion => (0.005..=0.3, -10.0..=-0.02),
            Reflections => (0.02..=0.3, 2.0..=40.0),
            DepthOfField => (0.015..=0.5, -5.0..=5.0),
            MotionBlur => (0.01..=0.4, -5.0..=5.0),
            ExposureMeter => (0.5..=1.0, -150.0..=-20.0),
            VolumetricFog => (0.5..=1.0, 2.0..=60.0),
            ColorGrading => (0.5..=1.0, -20.0..=20.0),
        }
    }

    fn turn_on(self, app: &mut App, camera: Entity) {
        let add = |app: &mut App, feature| app.world.resource_mut::<AcaciaRenderer>().add_feature(feature);
        match self {
            Bloom => add(app, Box::new(AcaciaBloomFeature::new())),
            TemporalAntiAliasing => add(app, Box::new(AcaciaTemporalAntiAliasingFeature::new())),
            AmbientOcclusion => {
                app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
                    ssao: Some(Default::default()),
                    ..Default::default()
                }));
            }
            Reflections => {
                app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
                    ssr: Some(Default::default()),
                    ..Default::default()
                }));
            }
            DepthOfField => {
                add(app, Box::<AcaciaDepthOfFieldFeature>::default());
                allow_on_camera(app, camera, "acacia::depth_of_field");
                let mut view = app.world.get_component_mut::<Camera3D>(camera).unwrap();
                let mut lens = view.lens();
                lens.aperture = 1.4;
                lens.focus_distance = 2.0;
                view.set_lens(lens).unwrap();
            }
            MotionBlur => {
                add(app, Box::new(AcaciaMotionBlurFeature::new()));
                allow_on_camera(app, camera, "acacia::motion_blur");
            }
            ExposureMeter => {
                let mut view = app.world.get_component_mut::<Camera3D>(camera).unwrap();
                let mut exposure = view.exposure();
                exposure.mode = Some(ExposureMode::Automatic);
                view.set_exposure(exposure).unwrap();
            }
            VolumetricFog => {
                add(app, Box::new(AcaciaVolumetricFeature::new()));
                app.add_resource(VolumetricMedium {
                    density: 0.05,
                    scattering: 1.0,
                    absorption: 0.1,
                    anisotropy: 0.3,
                });
            }
            ColorGrading => {
                let mut grading = AcaciaColorGradingFeature::new();
                grading.set_contrast(1.2);
                grading.set_saturation(1.3);
                grading.set_temperature(0.2);
                add(app, Box::new(grading));
            }
        }
    }
}

/// These two effects draw only for a camera that asks for them.
fn allow_on_camera(app: &mut App, camera: Entity, feature: &str) {
    app.world
        .register_component::<CameraRenderOverrides>("CameraRenderOverrides");
    let mut overrides = CameraRenderOverrides::default();
    overrides.set_feature_enabled(feature, true);
    app.world.add_component(camera, overrides);
}

/// The room with `effects` on, under a directional light and an even sky, with
/// lamps bright enough to bloom, seen by a camera that turns one degree left
/// and right again from frame to frame.
struct PostFrame {
    effects: &'static [Effect],
    app: App,
    camera: Entity,
    turned: bool,
    picture: Picture,
}

impl PostFrame {
    fn new(gpu: &GpuDevice, effects: &'static [Effect]) -> Self {
        let (mut app, camera) = frame_room::room(gpu);
        app.add_resource(uniform_sky::uniform_sky(gpu, 0.4));
        for column in 0..4 {
            scenes::spawn_box(
                &mut app,
                scenes::white()
                    .with_emissive_color([1.0, 0.8, 0.5])
                    .with_emissive_strength(64.0),
                acacia_ecs::engine::world_transform_3d(
                    scenes::FACE + Vec3::new(column as f32 * 5.0 - 7.5, 4.6, 1.0),
                    Quat::IDENTITY,
                    Vec3::new(1.5, 0.3, 0.3),
                ),
            );
        }
        let sun = app.world.spawn();
        app.world
            .add_component(sun, DirectionalLight3D::default().with_intensity(2.0).unwrap());
        app.world.add_component(
            sun,
            acacia_ecs::engine::world_transform_3d(
                Vec3::ZERO,
                Quat::from_rotation_y(PI * 0.8) * Quat::from_rotation_x(0.5),
                Vec3::ONE,
            ),
        );
        for effect in effects {
            effect.turn_on(&mut app, camera);
        }
        let mut turned = false;
        let picture = frame_room::warm_up(&mut app, gpu, |app| turn(app, camera, &mut turned));
        for effect in effects {
            for pass in effect.passes() {
                assert!(
                    picture.has_pass(|name| name == *pass),
                    "{effect:?} must draw its pass `{pass}`"
                );
            }
        }
        Self {
            effects,
            app,
            camera,
            turned,
            picture,
        }
    }

    /// Assert that the frame shows its effects, against the same frame
    /// without them, which shows the lit room.
    fn assert_shown(&self, gpu: &GpuDevice) {
        let made;
        let plain = if self.effects.is_empty() {
            self
        } else {
            made = Self::new(gpu, &[]);
            &made
        };
        let light = plain.picture.light();
        assert!((90.0..=240.0).contains(&light), "the room must be lit, is {light}");
        for effect in self.effects {
            for pass in effect.passes() {
                assert_eq!(
                    plain.picture.has_pass(|name| name == *pass),
                    *pass == "tonemap",
                    "`{pass}` without {effect:?}"
                );
            }
        }
        let (share, light) = match self.effects {
            [] => return,
            [effect] => effect.change(),
            // Of the usual effects the exposure changes the picture most.
            _ => ExposureMeter.change(),
        };
        self.picture
            .assert_changed(&plain.picture, &format!("{:?}", self.effects), share, light);
    }
}

fn with(effects: &'static [Effect]) -> &'static [Effect] {
    effects
}

/// The microseconds the passes `names` took the GPU, each of which must be in
/// the frame.
fn passes_time(passes: &[(String, f64)], names: &[&str]) -> f64 {
    for name in names {
        assert!(
            passes.iter().any(|(pass, _)| pass == name),
            "the frame lost its pass `{name}`"
        );
    }
    scenes::pass_time(passes, |pass| names.contains(&pass))
}

fn turn(app: &mut App, camera: Entity, turned: &mut bool) {
    *turned = !*turned;
    let yaw = PI
        + if *turned {
            0.5_f32.to_radians()
        } else {
            -0.5_f32.to_radians()
        };
    let mut transform = app.world.get_component_mut::<WorldTransform3D>(camera).unwrap();
    *transform =
        acacia_ecs::engine::world_transform_3d(transform.position().to_glam(), Quat::from_rotation_y(yaw), Vec3::ONE);
}

fn benchmark_suite(c: &mut Criterion) {
    let gpu = frame_device::gpu_or_exit();
    frame_device::record_adapter(&gpu);
    let mut group = c.benchmark_group("post");
    // Criterion plans its frames from their GPU time, which is less than they
    // take of the wall clock.
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(50));
    group.measurement_time(Duration::from_millis(50));

    // Criterion calls a case several times: the frame it draws is made once.
    let mut frame: Option<PostFrame> = None;
    criterion_parameterized_cases!(
        group,
        [
            ("post.frame-plain.1080p", with(&[])),
            ("post.frame-usual.1080p", with(&USUAL)),
            ("post.bloom.1080p", with(&[Bloom])),
            ("post.temporal-anti-aliasing.1080p", with(&[TemporalAntiAliasing])),
            ("post.ssao.1080p", with(&[AmbientOcclusion])),
            ("post.ssr.1080p", with(&[Reflections])),
            ("post.depth-of-field.1080p", with(&[DepthOfField])),
            ("post.motion-blur.1080p", with(&[MotionBlur])),
            ("post.exposure-meter.1080p", with(&[ExposureMeter])),
            ("post.volumetric-fog.1080p", with(&[VolumetricFog])),
            ("post.color-grading.1080p", with(&[ColorGrading])),
        ],
        |b, &effects| {
            if frame.as_ref().is_none_or(|frame| frame.effects != effects) {
                let made = PostFrame::new(&gpu, effects);
                made.assert_shown(&gpu);
                frame = Some(made);
            }
            let PostFrame {
                app, camera, turned, ..
            } = frame.as_mut().expect("the case made its frame");
            frame_room::time_frames(
                b,
                app,
                &gpu,
                |app| turn(app, *camera, turned),
                |passes| match effects {
                    [effect] => passes_time(passes, effect.passes()),
                    _ => scenes::pass_time(passes, |_| true),
                },
            );
        },
    );
    group.finish();
    drop(frame);

    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

criterion_group!(benches, benchmark_suite);
fn main() {
    frame_device::run(benches);
}
