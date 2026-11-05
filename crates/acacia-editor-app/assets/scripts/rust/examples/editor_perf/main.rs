//! The editor UI's frame cost under scripted input.
//!
//! The editor shell runs in this process through the headless editor driver
//! and draws into an offscreen target on the GPU the test adapter selection
//! picks, so the same command measures it on every platform without a
//! window system. Each scenario runs on a fresh editor for a fixed number of
//! frames; the engine's schedule profiler times every frame and its parts,
//! and the UI's work counters count what the frames did.
//!
//! `--compare` sets two reports side by side: counters exactly, frame
//! times with their spread. It reports what moved and never fails.
//!
//! ```text
//! editor-perf [--project <dir>] [--scenario <name>]... [--frames <n>] [--out <report.json>]
//! editor-perf --compare <before.json> <after.json>
//! ```

mod compare;
mod measure;
mod report;
mod rig;
mod scenarios;
#[path = "../../../../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use report::Report;
use scenarios::{MIN_FRAMES, Scenario};

const USAGE: &str = "usage: editor-perf [--project <dir>] [--scenario <name>]... \
                     [--frames <n>] [--out <report.json>]\n\
                     \x20      editor-perf --compare <before.json> <after.json>\n\
                     scenarios: idle profiler orbit inspector hierarchy";

struct Options {
    project: Option<PathBuf>,
    scenarios: Vec<Scenario>,
    frames: usize,
    out: PathBuf,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Options {
            project: None,
            scenarios: Vec::new(),
            frames: 120,
            out: PathBuf::from("target/editor-perf/report.json"),
        };
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
            match arg.as_str() {
                "--project" => options.project = Some(PathBuf::from(value()?)),
                "--scenario" => {
                    let name = value()?;
                    let scenario =
                        Scenario::parse(&name).ok_or_else(|| format!("no scenario `{name}`"))?;
                    options.scenarios.push(scenario);
                }
                "--frames" => {
                    let frames = value()?;
                    options.frames = frames
                        .parse()
                        .ok()
                        .filter(|frames| *frames >= MIN_FRAMES)
                        .ok_or_else(|| format!("--frames takes a count of {MIN_FRAMES} or more"))?;
                }
                "--out" => options.out = PathBuf::from(value()?),
                "--compare" => {
                    return Err("--compare takes two reports and nothing else".to_owned());
                }
                _ => return Err(format!("unknown argument `{arg}`")),
            }
        }
        if options.scenarios.is_empty() {
            options.scenarios = Scenario::ALL.to_vec();
        }
        Ok(options)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, before, after] = args.as_slice() {
        if flag == "--compare" {
            return compare_reports(Path::new(before), Path::new(after));
        }
    }
    let options = match Options::parse(args.into_iter()) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("editor-perf: {error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        eprintln!("editor-perf: no GPU adapter to draw the editor with");
        return ExitCode::FAILURE;
    };
    let report = Report::measure(
        &gpu,
        options.project.as_deref(),
        &options.scenarios,
        options.frames,
    );
    print!("{}", report.table());
    if let Err(error) = report.write(&options.out) {
        eprintln!("editor-perf: writing {}: {error}", options.out.display());
        return ExitCode::FAILURE;
    }
    println!("report {}", options.out.display());
    ExitCode::SUCCESS
}

/// Print the compare of two reports. A compare never fails; only a report
/// that cannot be read stops it.
fn compare_reports(before: &Path, after: &Path) -> ExitCode {
    let read = |path: &Path| {
        Report::read(path)
            .inspect_err(|error| eprintln!("editor-perf: reading {}: {error}", path.display()))
    };
    let (Ok(before), Ok(after)) = (read(before), read(after)) else {
        return ExitCode::from(2);
    };
    let rows = compare::compare(&before, &after);
    print!("{}", compare::render(&before, &after, &rows));
    ExitCode::SUCCESS
}
