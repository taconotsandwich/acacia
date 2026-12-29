//! What water costs the GPU at 1920x1080: its passes, and the whole frame with
//! an ocean and without.
//!
//! The update of the wave cascades is no pass of the frame, so the GPU
//! profiler does not see it and the frame cases leave it out.

use std::time::Duration;

use acacia_app::App;
use acacia_benchmark_support::criterion_parameterized_cases;
use acacia_gpu::GpuDevice;
use criterion::{Criterion, SamplingMode, criterion_group};

mod frame_device;
#[allow(dead_code, reason = "the frame helpers serve several benchmarks")]
mod frame_room;
#[allow(dead_code, reason = "the scenes serve several benchmarks, and each draws its own")]
mod render_pass_scenes;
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
    group.finish();
    drop(scene);

    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

criterion_group!(benches, benchmark_suite);
fn main() {
    frame_device::run(benches);
}
