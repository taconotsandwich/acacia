use std::{env, path::PathBuf};

use acacia_benchmark_support::{record_measurement, set_case};

#[allow(
    dead_code,
    reason = "instruction cases and image checks share this oracle"
)]
#[path = "../benches/support/subsurface_quality.rs"]
mod oracle;

fn main() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    let command = arguments.next().ok_or("missing command")?;
    if command == "prepare" {
        let root = PathBuf::from(arguments.next().ok_or("missing engine root")?);
        let destination = PathBuf::from(arguments.next().ok_or("missing fixture directory")?);
        if !root.is_dir() || arguments.next().is_some() {
            return Err("prepare requires the engine root and fixture directory".into());
        }
        return oracle::prepare(&destination);
    }
    if command != "run" {
        return Err("usage: subsurface_counters prepare ROOT DEST | run DEST".into());
    }
    let directory = PathBuf::from(
        arguments
            .next()
            .ok_or("missing prepared fixture directory")?,
    );
    if arguments.next().is_some() {
        return Err("unexpected execution argument".into());
    }
    let fixture = oracle::load(&directory)?;
    set_case("shader.subsurface.reference.vector-storage");
    record_measurement(
        "bytes",
        (fixture.source.len() * 3 * std::mem::size_of::<f64>()) as f64,
    );
    let reference = oracle::check(
        &fixture.signals[0],
        0,
        oracle::reference::TEXEL,
        true,
        |_| {},
    );
    assert!(reference.accepted);
    set_case("shader.subsurface.oracle.signal-storage");
    record_measurement("bytes", reference.signal_storage_bytes as f64);
    Ok(())
}
