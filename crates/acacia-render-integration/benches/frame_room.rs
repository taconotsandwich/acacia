//! The room the frame benchmarks draw at 1920x1080, and the picture they
//! check: a case that draws nothing of what it times must fail.

use acacia_core::engine::ToScript;
use std::ops::RangeInclusive;
use std::time::Duration;

use acacia_app::{App, Time};
use acacia_benchmark_support::record_measurement;
use acacia_ecs::Entity;
use acacia_gpu::GpuDevice;
use acacia_material::PbrMaterial;
use acacia_render::{FrameTargetDescriptor, GpuProfiler};
use criterion::Bencher;
use glam::{Quat, Vec3};

use crate::{frame_device, render_pass_scenes as scenes};
use scenes::{FACE, HEIGHT, WIDTH};

/// Frames drawn before a scene is read or timed: a temporal effect has a
/// history by then, and every pipeline is built.
const WARM_FRAMES: usize = 8;
const FRAME_SECONDS: f32 = 1.0 / 60.0;

fn placed(position: Vec3, scale: Vec3) -> acacia_ecs::WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(position, Quat::IDENTITY, scale)
}

/// The white wall behind a polished metal floor and four rows of boxes at
/// different depths, which fill the view. Returns the app and its camera.
pub(crate) fn room(gpu: &GpuDevice) -> (App, Entity) {
    let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT).with_debug_readback();
    let (mut app, camera) = scenes::wall_app(gpu, target);
    scenes::spawn_box(
        &mut app,
        scenes::white().with_metallic(1.0).with_roughness(0.1),
        placed(FACE + Vec3::new(0.0, -5.0, 6.0), Vec3::new(32.0, 1.0, 12.0)),
    );
    for index in 0..32_u32 {
        let (column, row) = (index % 8, index / 8);
        let position = Vec3::new(
            column as f32 * 2.5 - 8.75,
            row as f32 * 2.2 - 3.9,
            1.0 + ((column + row * 3) % 5) as f32,
        );
        let reflectance = Vec3::new(0.2 + 0.1 * column as f32, 0.8 - 0.15 * row as f32, 0.5);
        scenes::spawn_box(
            &mut app,
            PbrMaterial::default()
                .with_base_color(acacia_core::Color::from_linear(reflectance.extend(1.0).to_script()))
                .with_roughness(0.6),
            placed(FACE + position, Vec3::splat(1.2)),
        );
    }
    (app, camera)
}

/// Render the frame 1/60 second after the last. Returns its passes and the
/// microseconds each took the GPU.
pub(crate) fn next_frame(app: &mut App, gpu: &GpuDevice) -> Vec<(String, f64)> {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_seconds_before_schedule(FRAME_SECONDS);
    scenes::frame_passes(app, gpu)
}

/// Draw the scene's first frames, each after `before_frame`, and return what
/// the last one drew.
pub(crate) fn warm_up(app: &mut App, gpu: &GpuDevice, mut before_frame: impl FnMut(&mut App)) -> Picture {
    scenes::start_timing(app, gpu);
    // The six faces of a reflection capture draw more passes than the
    // profiler times by default.
    let profiler = GpuProfiler::with_capacity(gpu, 512).expect("GPU timestamps required for timing");
    app.world.insert_resource(profiler);
    let mut passes = Vec::new();
    for _ in 0..WARM_FRAMES {
        before_frame(app);
        passes = next_frame(app, gpu);
    }
    Picture {
        passes: passes.into_iter().map(|(name, _)| name).collect(),
        pixels: frame_device::read_frame(app, gpu),
    }
}

/// What a frame drew: its passes and its pixels.
pub(crate) struct Picture {
    passes: Vec<String>,
    pixels: Vec<u8>,
}

impl Picture {
    pub(crate) fn has_pass(&self, selects: impl Fn(&str) -> bool) -> bool {
        self.passes.iter().any(|pass| selects(pass))
    }

    /// The mean of the picture's colours, of 255 steps.
    pub(crate) fn light(&self) -> f64 {
        let pixels = self.pixels.as_chunks::<4>().0;
        let sum: f64 = pixels
            .iter()
            .flat_map(|pixel| &pixel[..3])
            .map(|&step| f64::from(step))
            .sum();
        sum / (pixels.len() * 3) as f64
    }

    /// Assert that `case` changed a share of the pixels of `plain` within
    /// `share` by more than two of 255 steps, and added steps of light within
    /// `light` to their mean. A pass that ran without drawing leaves the
    /// picture as it was, or black behind it.
    pub(crate) fn assert_changed(
        &self,
        plain: &Self,
        case: &str,
        share: RangeInclusive<f64>,
        light: RangeInclusive<f64>,
    ) {
        assert_eq!(self.pixels.len(), plain.pixels.len());
        let (now, before) = (self.pixels.as_chunks::<4>().0, plain.pixels.as_chunks::<4>().0);
        let changed = now
            .iter()
            .zip(before)
            .filter(|(now, before)| now.iter().zip(*before).any(|(a, b)| a.abs_diff(*b) > 2))
            .count() as f64
            / now.len() as f64;
        let added = self.light() - plain.light();
        assert!(
            share.contains(&changed) && light.contains(&added),
            "{case} must change the picture: it changed {changed:.4} of the pixels, want {share:?}, \
             and added {added:.4} steps of light, want {light:?}"
        );
    }
}

/// Record the microseconds `value` finds in the passes of each frame. Criterion
/// is told the time of the whole frame, to plan as many frames for a short pass
/// as for a long one. No frame may build a pipeline or lose its times.
pub(crate) fn time_frames(
    bencher: &mut Bencher<'_>,
    app: &mut App,
    gpu: &GpuDevice,
    mut before_frame: impl FnMut(&mut App),
    value: impl Fn(&[(String, f64)]) -> f64,
) {
    bencher.iter_custom(|frames| {
        let built = gpu.pipeline_cache().statistics();
        let dropped = app.world.resource::<GpuProfiler>().dropped_frames();
        let mut total = 0.0;
        for _ in 0..frames {
            before_frame(app);
            let passes = next_frame(app, gpu);
            let micros = value(&passes);
            assert!(micros > 0.0, "the timed passes must take the GPU time");
            record_measurement("gpu-nanoseconds", micros * 1_000.0);
            total += scenes::pass_time(&passes, |_| true);
        }
        let now = gpu.pipeline_cache().statistics();
        assert_eq!(
            (now.render_builds, now.compute_builds),
            (built.render_builds, built.compute_builds),
            "a timed frame built a pipeline"
        );
        assert_eq!(
            app.world.resource::<GpuProfiler>().dropped_frames(),
            dropped,
            "a timed frame lost its times"
        );
        Duration::from_secs_f64(total / 1e6)
    });
}
