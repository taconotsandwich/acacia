use std::{
    path::Path,
    time::{Duration, Instant},
};

use acacia_benchmark_support::{Instructions, record_measurement, set_case};
use acacia_script_cs::hosting::{
    abi::ManagedHostKind, bridge::CoreClrHost, runtime::CoreClrRuntime,
};
use criterion::measurement::Measurement;

#[path = "support/prepare_audio.rs"]
mod prepare;
#[path = "support/audio_processors.rs"]
mod workload;

fn counted(render: &mut dyn FnMut(), iterations: usize, _: u32) -> workload::BatchMeasurement {
    Instructions.start();
    for _ in 0..iterations {
        render();
    }
    let _ = Instructions.end(());
    workload::BatchMeasurement::default()
}

fn realtime(render: &mut dyn FnMut(), iterations: usize, rate: u32) -> workload::BatchMeasurement {
    let budget = Duration::from_secs_f64(512.0 / f64::from(rate));
    let mut result = workload::BatchMeasurement::default();
    for _ in 0..iterations {
        let started = Instant::now();
        render();
        let elapsed = started.elapsed();
        result.maximum = result.maximum.max(elapsed);
        result.deadline_misses += u64::from(elapsed > budget);
    }
    result
}

fn probe(
    kind: &str,
    runtime: &CoreClrRuntime,
    assembly: &Path,
    pressure: bool,
    batch: workload::BatchHook,
) -> workload::Measurement {
    match kind {
        "dsp-bus" => workload::dsp(runtime, assembly, false, pressure, batch),
        "dsp-voice" => workload::dsp(runtime, assembly, true, pressure, batch),
        "spatializer" => workload::spatializer(runtime, assembly, pressure, batch),
        _ => panic!("unknown managed audio probe: {kind}"),
    }
}

fn retain_exports() {
    acacia_audio::ffi::retain_domain_ffi_exports();
    std::hint::black_box(
        acacia_script_cs::acacia_ffi_main_program_marker as extern "C" fn() -> u32,
    );
    std::hint::black_box(
        acacia_script_cs::acacia_get_last_error as unsafe extern "C" fn(*mut u8, i32) -> i32,
    );
    std::hint::black_box(acacia_script_cs::acacia_clear_error as extern "C" fn());
}

fn execute(destination: &Path, kind: &str) {
    let (assembly, config) = prepare::paths(destination);
    retain_exports();
    let host = CoreClrHost::init(&config, ManagedHostKind::Editor)
        .expect("initialize the prepared managed processor host");
    prepare::record_runtime(destination, host.runtime(), &assembly, &config);
    if kind == "realtime" {
        for kind in ["dsp-bus", "dsp-voice", "spatializer"] {
            let result = probe(kind, host.runtime(), &assembly, true, realtime);
            set_case(&format!("managed.audio.{kind}.callback"));
            record_measurement("nanoseconds", result.maximum.as_nanos() as f64);
            record_measurement("count", result.deadline_misses as f64);
            record_measurement("bytes", result.allocated_bytes as f64);
        }
    } else {
        set_case(&format!("managed.audio.{kind}"));
        let result = probe(kind, host.runtime(), &assembly, false, counted);
        record_measurement("bytes", result.allocated_bytes as f64);
    }
}

pub(crate) fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, root, destination, kind] if action == "prepare" => {
            validate_kind(kind);
            prepare::prepare(Path::new(root), Path::new(destination), kind == "realtime");
        }
        [action, destination, kind] if action == "run" => {
            validate_kind(kind);
            execute(Path::new(destination), kind);
        }
        [action, destination, kind, flag] if action == "run" && flag == "--test" => {
            validate_kind(kind);
            execute(Path::new(destination), kind);
        }
        _ => panic!("expected prepare ROOT DEST MODE or run DEST MODE [--test]"),
    }
}

fn validate_kind(kind: &str) {
    assert!(
        matches!(kind, "dsp-bus" | "dsp-voice" | "spatializer" | "realtime"),
        "unknown managed audio workload: {kind}"
    );
}
