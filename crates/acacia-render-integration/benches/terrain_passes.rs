//! What a 3D terrain costs the GPU at 1920x1080: its G-buffer pass near the
//! ground and from above, and its part of the sun's shadow cascades.

use std::ops::RangeInclusive;
use std::time::Duration;

use acacia_benchmark_support::criterion_parameterized_cases;
use acacia_gpu::GpuDevice;
use criterion::{Criterion, SamplingMode, criterion_group};

mod frame_device;
#[allow(dead_code, reason = "the frame helpers serve several benchmarks")]
mod frame_room;
#[allow(dead_code, reason = "the scenes serve several benchmarks, and each draws its own")]
mod render_pass_scenes;
#[allow(dead_code, reason = "the scene serves the pass and the recording benchmark")]
mod terrain_scene;

use frame_room::Picture;
use render_pass_scenes as scenes;
use terrain_scene::{Hills, View};

/// What a case draws, and the passes it times.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    GBuffer(View),
    ShadowCascades,
}

impl Case {
    fn view(self) -> View {
        match self {
            Self::GBuffer(view) => view,
            Self::ShadowCascades => View::NearGround,
        }
    }

    fn times(self, pass: &str) -> bool {
        match self {
            Self::GBuffer(_) => pass == "terrain_gbuffer",
            Self::ShadowCascades => pass.starts_with("terrain_shadow_cascade_"),
        }
    }

    /// The scene and its last warm-up frame, `with` what the case times.
    fn draw(self, gpu: &GpuDevice, with: bool) -> (Hills, Picture) {
        let mut hills = Hills::new(gpu, self.view(), with || self == Self::ShadowCascades);
        hills.keep_full_heights();
        if with && self == Self::ShadowCascades {
            hills.cast_shadows(gpu);
        }
        let (app, deliver) = hills.split();
        let picture = frame_room::warm_up(app, gpu, deliver);
        (hills, picture)
    }

    /// The share of the picture the timed passes change, and the light they
    /// add, in steps of 255.
    fn change(self) -> (RangeInclusive<f64>, RangeInclusive<f64>) {
        match self {
            Self::GBuffer(View::NearGround) => (0.4..=0.8, -200.0..=200.0),
            Self::GBuffer(View::FromAbove) => (0.99..=1.0, -200.0..=200.0),
            Self::ShadowCascades => (0.03..=0.2, -6.0..=-0.5),
        }
    }

    /// The scene, drawn, after a check that its passes ran and show in the
    /// picture.
    fn start(self, gpu: &GpuDevice) -> Hills {
        let (hills, picture) = self.draw(gpu, true);
        let [_, loading, active] = hills.tiles();
        assert!(loading == 0 && active > 40, "{active} tiles are active, {loading} load");
        assert!(
            picture.has_pass(|pass| self.times(pass)),
            "{self:?} must draw its passes"
        );
        let (_, plain) = self.draw(gpu, false);
        let (share, light) = self.change();
        picture.assert_changed(&plain, &format!("{self:?}"), share, light);
        hills
    }
}

fn benchmark_suite(c: &mut Criterion) {
    let gpu = frame_device::gpu_or_exit();
    frame_device::record_adapter(&gpu);
    let mut group = c.benchmark_group("terrain-pass");
    // Criterion plans its frames from their GPU time, which is less than they
    // take of the wall clock.
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(50));
    group.measurement_time(Duration::from_millis(50));

    // Criterion calls a case several times: the scene it draws is made once.
    let mut scene: Option<(Case, Hills)> = None;
    criterion_parameterized_cases!(
        group,
        [
            ("terrain-pass.near-ground.1080p", Case::GBuffer(View::NearGround)),
            ("terrain-pass.from-above.1080p", Case::GBuffer(View::FromAbove)),
            ("terrain-pass.shadow-cascades.1080p", Case::ShadowCascades),
        ],
        |b, &case| {
            if scene.as_ref().is_none_or(|(made, _)| *made != case) {
                scene = Some((case, case.start(&gpu)));
            }
            let (_, hills) = scene.as_mut().expect("the case made its scene");
            frame_room::time_frames(
                b,
                &mut hills.app,
                &gpu,
                |_| {},
                |passes| scenes::pass_time(passes, |pass| case.times(pass)),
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
