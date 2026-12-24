use std::{env, path::PathBuf, sync::Arc, time::Duration};

use acacia_benchmark_support::Instructions;
use acacia_gpu::GpuDevice;
use acacia_shader::ShaderLibrary;
use criterion::{Criterion, measurement::Measurement};

#[path = "support/pipeline_warmup_setup.rs"]
mod setup;
#[path = "support/pipeline_warmup.rs"]
mod workload;

#[path = "support/line_frames.rs"]
mod line_frames;

use workload::{SceneEvent, ScenePhase};

/// A fresh GPU and the shader library the registry prepared for it.
fn prepared_gpu() -> (GpuDevice, Arc<ShaderLibrary>) {
    let directory = PathBuf::from(
        env::var_os("ACACIA_BENCH_FIXTURE").expect("the registry must prepare the pipeline shader library"),
    );
    let gpu = GpuDevice::new_with_config(&acacia_gpu_test_support::gpu_test_graphics_config())
        .expect("initialize benchmark GPU");
    let shaders = setup::load(&directory, &gpu).expect("load prepared shader library");
    acacia_benchmark_support::record_context(
        "gpu-adapter",
        &acacia_gpu::test_helpers::GpuFacts::from_device(&gpu).evidence_line(),
    );
    (gpu, shaders)
}

fn phase(b: &mut criterion::Bencher<'_, Instructions>, selected: ScenePhase) {
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let (gpu, shaders) = prepared_gpu();
            let counts = workload::exercise(&gpu, shaders, false, |event| match event {
                SceneEvent::Begin(phase) if phase == selected => Instructions.start(),
                SceneEvent::End(phase) if phase == selected => {
                    Instructions.end(());
                }
                SceneEvent::GpuFrame { phase, nanoseconds } => {
                    std::hint::black_box((phase, nanoseconds));
                }
                _ => {}
            });
            std::hint::black_box((
                counts.warm_elapsed,
                counts.warm_pipelines,
                counts.misses,
                counts.miss_stall_nanoseconds,
                counts.compile_nanoseconds,
                counts.hits,
                counts.native_builds,
                counts.dropped_gpu_frames,
            ));
        }
        Duration::ZERO
    });
}

/// Count one frame of `lines` lines and `trails` moving trails, seen by a
/// camera that moves in that frame or stands still.
fn line_frame(b: &mut criterion::Bencher<'_, Instructions>, &(lines, trails, camera_moves): &(usize, usize, bool)) {
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let (gpu, shaders) = prepared_gpu();
            let mut scene = line_frames::LineScene::new(&gpu, shaders, lines, trails);
            scene.step(camera_moves);
            Instructions.start();
            scene.frame();
            Instructions.end(());
            scene.finish();
        }
        Duration::ZERO
    });
}

fn run(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("pipeline-scene");
    acacia_benchmark_support::criterion_case!(group, "pipeline.scene.warm.cpu", |b| phase(b, ScenePhase::Warm));
    acacia_benchmark_support::criterion_case!(group, "pipeline.scene.frame.cpu", |b| phase(b, ScenePhase::Frame));
    acacia_benchmark_support::criterion_case!(group, "pipeline.scene.miss-frame.cpu", |b| phase(
        b,
        ScenePhase::MissFrame
    ));
    group.finish();

    // Indie, AA and AAA counts of 64-point lines, then with a tenth, a fifth
    // and three tenths of them trails instead.
    let mut group = c.benchmark_group("line-frame");
    acacia_benchmark_support::criterion_parameterized_cases!(
        group,
        [
            ("line.frame.indie.cpu", (50, 0, true)),
            ("line.frame.indie.trails-10.cpu", (45, 5, true)),
            ("line.frame.indie.trails-20.cpu", (40, 10, true)),
            ("line.frame.indie.trails-30.cpu", (35, 15, true)),
            ("line.frame.aa.cpu", (500, 0, true)),
            ("line.frame.aa.trails-10.cpu", (450, 50, true)),
            ("line.frame.aa.trails-20.cpu", (400, 100, true)),
            ("line.frame.aa.trails-30.cpu", (350, 150, true)),
            ("line.frame.aaa.cpu", (5000, 0, true)),
            ("line.frame.aaa.trails-10.cpu", (4500, 500, true)),
            ("line.frame.aaa.trails-20.cpu", (4000, 1000, true)),
            ("line.frame.aaa.trails-30.cpu", (3500, 1500, true)),
            ("line.still-frame.indie.cpu", (50, 0, false)),
            ("line.still-frame.aa.cpu", (500, 0, false)),
            ("line.still-frame.aaa.cpu", (5000, 0, false)),
        ],
        line_frame
    );
    group.finish();
}

fn main() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    if arguments.next().is_some_and(|argument| argument == "prepare") {
        let root = PathBuf::from(arguments.next().ok_or("missing engine root")?);
        let destination = PathBuf::from(arguments.next().ok_or("missing fixture directory")?);
        if !root.is_dir() || arguments.next().is_some() {
            return Err("prepare requires the engine root and fixture directory".into());
        }
        return setup::prepare(&destination);
    }
    let mut criterion = Criterion::default()
        .with_measurement(Instructions)
        .configure_from_args();
    run(&mut criterion);
    criterion.final_summary();
    Ok(())
}
