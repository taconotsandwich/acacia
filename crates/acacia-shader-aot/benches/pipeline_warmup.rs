use std::{env, path::PathBuf, time::Duration};

use acacia_benchmark_support::Instructions;
use criterion::{Criterion, measurement::Measurement};

#[allow(
    dead_code,
    reason = "the latency entrypoint also uses GPU events and diagnostic counters"
)]
#[path = "support/pipeline_warmup.rs"]
mod workload;

use workload::{SceneEvent, ScenePhase};

fn phase(b: &mut criterion::Bencher<'_, Instructions>, selected: ScenePhase) {
    let directory = PathBuf::from(
        env::var_os("ACACIA_BENCH_FIXTURE")
            .expect("the registry must prepare the pipeline shader library"),
    );
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let gpu = acacia_gpu::GpuDevice::new_with_config(
                &acacia_gpu_test_support::gpu_test_graphics_config(),
            )
            .expect("initialize benchmark GPU");
            let shaders = workload::load(&directory, &gpu).expect("load prepared shader library");
            acacia_benchmark_support::record_context(
                "gpu-adapter",
                &format!("{:?}", gpu.adapter_info()),
            );
            workload::exercise(&gpu, shaders, false, |event| match event {
                SceneEvent::Begin(phase) if phase == selected => Instructions.start(),
                SceneEvent::End(phase) if phase == selected => {
                    Instructions.end(());
                }
                _ => {}
            });
        }
        Duration::ZERO
    });
}

fn run(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("pipeline-scene");
    acacia_benchmark_support::criterion_case!(group, "pipeline.scene.warm.cpu", |b| phase(
        b,
        ScenePhase::Warm
    ));
    acacia_benchmark_support::criterion_case!(group, "pipeline.scene.frame.cpu", |b| phase(
        b,
        ScenePhase::Frame
    ));
    acacia_benchmark_support::criterion_case!(group, "pipeline.scene.miss-frame.cpu", |b| phase(
        b,
        ScenePhase::MissFrame
    ));
}

fn main() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    if arguments
        .next()
        .is_some_and(|argument| argument == "prepare")
    {
        let root = PathBuf::from(arguments.next().ok_or("missing engine root")?);
        let destination = PathBuf::from(arguments.next().ok_or("missing fixture directory")?);
        if !root.is_dir() || arguments.next().is_some() {
            return Err("prepare requires the engine root and fixture directory".into());
        }
        return workload::prepare(&destination);
    }
    let mut criterion = Criterion::default()
        .with_measurement(Instructions)
        .configure_from_args();
    run(&mut criterion);
    criterion.final_summary();
    Ok(())
}
