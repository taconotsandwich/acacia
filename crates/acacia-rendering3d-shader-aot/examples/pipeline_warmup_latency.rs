use std::{env, path::PathBuf, time::Instant};

use acacia_benchmark_support::{record_context, record_measurement, set_case};

#[path = "../benches/support/pipeline_warmup_setup.rs"]
mod setup;
#[path = "../benches/support/pipeline_warmup.rs"]
mod workload;

use workload::{SceneEvent, ScenePhase};

fn main() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    let command = arguments.next().ok_or("missing command")?;
    if command == "prepare" {
        let root = PathBuf::from(arguments.next().ok_or("missing engine root")?);
        let destination = PathBuf::from(arguments.next().ok_or("missing fixture directory")?);
        if !root.is_dir() || arguments.next().is_some() {
            return Err("prepare requires the engine root and fixture directory".into());
        }
        return setup::prepare(&destination);
    }
    if command != "run" {
        return Err("usage: pipeline_warmup_latency prepare ROOT DEST | run DEST".into());
    }
    let directory = PathBuf::from(
        arguments
            .next()
            .ok_or("missing prepared fixture directory")?,
    );
    if arguments.next().is_some() {
        return Err("unexpected execution argument".into());
    }
    let started = Instant::now();
    let gpu = acacia_gpu::GpuDevice::new_with_config(
        &acacia_gpu_test_support::gpu_test_graphics_config(),
    )
    .map_err(|error| error.to_string())?;
    let shaders = setup::load(&directory, &gpu)?;
    let mut first_frame = None;
    let mut gpu_frames = Vec::with_capacity(7);
    let counts = workload::exercise(&gpu, shaders, true, |event| match event {
        SceneEvent::FirstFrame => {
            first_frame = Some(started.elapsed());
        }
        SceneEvent::GpuFrame { phase, nanoseconds } => {
            gpu_frames.push((phase, nanoseconds));
        }
        SceneEvent::Begin(phase) | SceneEvent::End(phase) => {
            std::hint::black_box(phase);
        }
    });
    record_context("gpu-adapter", &format!("{:?}", gpu.adapter_info()));
    record_context(
        "pipeline-scene-build-phase",
        "native pipeline creation is measured; shader artifacts are prepared",
    );
    set_case("pipeline.scene.warm.latency");
    record_measurement("nanoseconds", counts.warm_elapsed.as_secs_f64() * 1e9);
    set_case("pipeline.scene.first-frame.latency");
    record_measurement(
        "nanoseconds",
        first_frame
            .ok_or("first frame milestone missing")?
            .as_secs_f64()
            * 1e9,
    );
    set_case("pipeline.scene.compile.latency");
    record_measurement("nanoseconds", counts.compile_nanoseconds as f64);
    set_case("pipeline.scene.miss-stall.latency");
    record_measurement("nanoseconds", counts.miss_stall_nanoseconds as f64);
    for (phase, nanoseconds) in gpu_frames {
        set_case(match phase {
            ScenePhase::Frame => "pipeline.scene.frame.gpu",
            ScenePhase::MissFrame => "pipeline.scene.miss-frame.gpu",
            ScenePhase::RecoveryFrame => "pipeline.scene.recovery-frame.gpu",
            ScenePhase::Warm => unreachable!("warmup does not submit a frame"),
        });
        record_measurement("gpu-nanoseconds", nanoseconds);
    }
    for (id, count) in [
        ("pipeline.scene.warm-pipelines", counts.warm_pipelines),
        ("pipeline.scene.misses", counts.misses),
        ("pipeline.scene.hits", counts.hits),
        ("pipeline.scene.native-builds", counts.native_builds),
        (
            "pipeline.scene.dropped-gpu-frames",
            counts.dropped_gpu_frames,
        ),
    ] {
        set_case(id);
        record_measurement("count", count as f64);
    }
    Ok(())
}
