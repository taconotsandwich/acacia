//! What water costs the GPU at 1920x1080: the update of its wave cascades,
//! its passes, and the whole frame with an ocean and without.
//!
//! The cascades are no pass of the frame, so the frame cases leave them out.

use std::time::Duration;

use acacia_app::App;
use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases, record_measurement};
use acacia_gpu::GpuDevice;
use criterion::{Bencher, Criterion, SamplingMode, criterion_group};

mod frame_device;
#[allow(dead_code, reason = "the frame helpers serve several benchmarks")]
mod frame_room;
#[allow(dead_code, reason = "the scenes serve several benchmarks, and each draws its own")]
mod render_pass_scenes;
mod water_cascades;
mod water_scene;

use frame_room::Picture;
use render_pass_scenes as scenes;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    DryFrame,
    OceanFrame,
    Pass(&'static str),
}

/// The sea and its last warm-up frame.
fn draw(gpu: &GpuDevice, water: bool) -> (App, Picture) {
    let mut app = water_scene::sea(gpu, water);
    let picture = frame_room::warm_up(&mut app, gpu, |_| {});
    (app, picture)
}

/// The sea, after a check that the ocean's passes ran and cover most of the
/// floor, or that the dry frame has none of them and shows the lit floor.
fn start(gpu: &GpuDevice, water: bool) -> App {
    let (app, picture) = draw(gpu, water);
    for pass in ["water_scene", "water"] {
        assert_eq!(picture.has_pass(|name| name == pass), water, "the pass `{pass}`");
    }
    if water {
        let (_, dry) = draw(gpu, false);
        picture.assert_changed(&dry, "the ocean", 0.55..=0.8, -80.0..=-20.0);
    } else {
        assert!(picture.light() > 20.0, "the floor must be lit, is {}", picture.light());
    }
    app
}

/// Time the one submission the water makes for its cascades, after a check
/// that the clock counts little when a frame without water makes none.
fn time_cascades(b: &mut Bencher<'_>, gpu: &GpuDevice) {
    let [(_, dry), (mut app, ocean)] = [false, true].map(|water| {
        let mut app = water_scene::sea(gpu, water);
        water_cascades::install_clock(&mut app, gpu);
        frame_room::warm_up(&mut app, gpu, |_| {});
        let between = u64::from(water);
        let mut times = [0.0; 9].map(|_| water_cascades::next_frame(&mut app, gpu, between));
        times.sort_by(f64::total_cmp);
        (app, times[times.len() / 2])
    });
    assert!(
        ocean > 2.0 * dry,
        "the clock counts {ocean} ns with the cascades and {dry} ns without"
    );
    b.iter_custom(|frames| {
        let mut total = 0.0;
        for _ in 0..frames {
            let nanos = water_cascades::next_frame(&mut app, gpu, 1);
            record_measurement("gpu-nanoseconds", nanos);
            total += nanos;
        }
        Duration::from_secs_f64(total / 1e9)
    });
}

fn benchmark_suite(c: &mut Criterion) {
    let gpu = frame_device::gpu_or_exit();
    frame_device::record_adapter(&gpu);
    let mut group = c.benchmark_group("water-pass");
    // Criterion plans its frames from their GPU time, which is less than they
    // take of the wall clock.
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(50));
    group.measurement_time(Duration::from_millis(50));

    // Criterion calls a case several times: the scene it draws is made once.
    let mut scene: Option<(bool, App)> = None;
    criterion_parameterized_cases!(
        group,
        [
            ("water-pass.frame-dry.1080p", Case::DryFrame),
            ("water-pass.frame-ocean.1080p", Case::OceanFrame),
            ("water-pass.surface.1080p", Case::Pass("water")),
            ("water-pass.scene-copy.1080p", Case::Pass("water_scene")),
        ],
        |b, &case| {
            let water = case != Case::DryFrame;
            if scene.as_ref().is_none_or(|(made, _)| *made != water) {
                scene = Some((water, start(&gpu, water)));
            }
            let (_, app) = scene.as_mut().expect("the case made its scene");
            frame_room::time_frames(
                b,
                app,
                &gpu,
                |_| {},
                |passes| {
                    scenes::pass_time(passes, |pass| match case {
                        Case::Pass(name) => pass == name,
                        Case::DryFrame | Case::OceanFrame => true,
                    })
                },
            );
        },
    );
    criterion_case!(group, "water-pass.cascades.1-ocean", |b| time_cascades(b, &gpu));
    group.finish();
    drop(scene);

    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

criterion_group!(benches, benchmark_suite);
fn main() {
    frame_device::run(benches);
}
