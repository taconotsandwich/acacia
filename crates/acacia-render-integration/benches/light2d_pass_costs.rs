//! What 2D lights and their shadows cost the GPU over the same sprites
//! without lights, read from the timestamps of each pass.

use std::time::Duration;

use acacia_app::App;
use acacia_benchmark_support::criterion_parameterized_cases;
use criterion::{Criterion, SamplingMode, criterion_group};

mod gpu_timing;
#[allow(dead_code, reason = "the scenes serve several benchmarks, and each draws its own")]
mod render_pass_scenes;

use render_pass_scenes as scenes;
use scenes::lights2d::Lights;

/// Which passes of a frame a case times.
#[derive(Clone, Copy)]
enum Timed {
    /// All of them, so that scenes compare whole.
    Frame,
    /// The pass that lights every pixel of the view.
    Lighting,
    /// The pass that draws the shadow map.
    ShadowMap,
}

impl Timed {
    fn selects(self, pass: &str) -> bool {
        match self {
            Self::Frame => true,
            Self::Lighting => pass == "light2d",
            Self::ShadowMap => pass == "shadow2d",
        }
    }
}

fn benchmark_suite(c: &mut Criterion) {
    // A pass whose pipeline is still being built draws nothing.
    let gpu = gpu_timing::gpu_or_exit().with_pipeline_waiting(true);
    gpu_timing::record_adapter(&gpu);
    let mut group = c.benchmark_group("light2d");
    // Criterion plans its frames from the time it is told, which is far less
    // than a frame takes of the wall clock.
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(50));
    group.measurement_time(Duration::from_millis(50));

    // Criterion calls a case several times: the scene it draws is made once.
    let mut scene: Option<(Lights, App)> = None;
    criterion_parameterized_cases!(
        group,
        [
            ("light2d.none.frame", (Lights::None, Timed::Frame)),
            ("light2d.point.16.frame", (Lights::Points(16), Timed::Frame)),
            ("light2d.point.16.lighting", (Lights::Points(16), Timed::Lighting)),
            ("light2d.point.256.frame", (Lights::Points(256), Timed::Frame)),
            ("light2d.point.256.lighting", (Lights::Points(256), Timed::Lighting)),
            ("light2d.point-shadowed.16.frame", (Lights::Shadowed(16), Timed::Frame)),
            (
                "light2d.point-shadowed.16.lighting",
                (Lights::Shadowed(16), Timed::Lighting)
            ),
            (
                "light2d.point-shadowed.16.shadow-map",
                (Lights::Shadowed(16), Timed::ShadowMap)
            ),
        ],
        |b, &(lights, timed)| {
            if scene.as_ref().is_none_or(|(made, _)| *made != lights) {
                scene = Some((lights, scenes::lights2d::lit_scene(&gpu, lights)));
            }
            let (_, app) = scene.as_mut().expect("the case made its scene");
            gpu_timing::time_passes(b, app, &gpu, |pass| timed.selects(pass));
        },
    );
    group.finish();
    drop(scene);

    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

criterion_group!(benches, benchmark_suite);
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if let [action, _, destination] = args.as_slice()
        && action == "prepare"
    {
        scenes::prepare(std::path::Path::new(destination));
        return;
    }
    benches();
}
