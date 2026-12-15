use std::{env, fs, path::PathBuf, time::Instant};

use acacia_benchmark_support::{record_context, record_measurement, set_case};
use acacia_editor_app::tearoff_workload::{TearoffEvent, TearoffWorkload, prepare_fixture};

fn main() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    let command = arguments.next().ok_or("missing command")?;
    if command == "prepare" {
        let root = PathBuf::from(arguments.next().ok_or("missing engine root")?);
        let destination = PathBuf::from(arguments.next().ok_or("missing fixture directory")?);
        if !root.is_dir() || arguments.next().is_some() {
            return Err("prepare requires the engine root and fixture directory".into());
        }
        return prepare_fixture(&destination).map_err(|error| error.to_string());
    }
    if command != "run" {
        return Err("usage: tearoff_latency prepare ROOT DEST | run DEST".into());
    }
    let directory = PathBuf::from(arguments.next().ok_or("missing prepared fixture directory")?);
    if arguments.next().is_some() {
        return Err("unexpected execution argument".into());
    }
    let bytes = fs::read(directory.join("editor.acaciaui")).map_err(|error| error.to_string())?;
    let mut workload = TearoffWorkload::new(&bytes);
    let mut results = Vec::with_capacity(8);
    let mut started = Instant::now();
    let mut seen = [false; 4];
    workload.run(|event| match event {
        TearoffEvent::Trial(_) => {
            started = Instant::now();
            seen = [false; 4];
        }
        TearoffEvent::Frame(frame) => {
            let elapsed = started.elapsed();
            for (index, (id, ready)) in [
                ("editor.tearoff.first-layout", frame.laid_out),
                ("editor.tearoff.first-paint", frame.secondary_batches > 0),
                ("editor.tearoff.first-content", frame.chrome),
                ("editor.tearoff.first-presentable", frame.presentable),
            ]
            .into_iter()
            .enumerate()
            {
                if ready && !seen[index] {
                    seen[index] = true;
                    results.push((id, elapsed));
                }
            }
        }
        _ => {}
    });
    workload.finish().map_err(|error| error.to_string())?;
    if results.len() != 8 {
        return Err("a tearoff trial did not reach every milestone in five frames".into());
    }
    record_context("editor-tearoff-render-mode", "headless-ui-draw-lists");
    for (id, elapsed) in results {
        set_case(id);
        record_measurement("nanoseconds", elapsed.as_secs_f64() * 1e9);
    }
    Ok(())
}
