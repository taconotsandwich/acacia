//! The editor UI's frame cost under scripted input.
//!
//! The editor shell runs through the headless editor driver and draws into
//! an offscreen GPU target. The benchmark registry owns comparison and local
//! baselines; this executable records frame costs and UI work counters.

mod measure;
#[allow(dead_code)]
mod report;
mod rig;
mod scenarios;
#[path = "../../../../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;

use std::path::PathBuf;
use std::process::ExitCode;

use acacia_benchmark_support::{record_measurement, set_case};

use report::Report;
use scenarios::Scenario;

const USAGE: &str = "usage: editor-perf prepare ROOT DEST\n\
                     editor-perf run DEST";
const FRAMES: usize = 120;

fn execute(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let action = args.next().ok_or("missing action")?;
    if action == "prepare" {
        let root = PathBuf::from(args.next().ok_or("missing engine root")?);
        let destination = PathBuf::from(args.next().ok_or("missing fixture directory")?);
        if !root.is_dir() {
            return Err("prepare requires an engine root".into());
        }
        if args.next().is_some() {
            return Err("unexpected preparation argument".into());
        }
        return rig::prepare(&destination);
    }
    if action != "run" {
        return Err(format!("unknown action {action}"));
    }
    let directory = PathBuf::from(args.next().ok_or("missing prepared fixture directory")?);
    rig::require_fixture(&directory)?;
    let configured = std::env::var_os("ACACIA_BENCH_FIXTURE")
        .map(PathBuf::from)
        .ok_or("the benchmark registry must provide ACACIA_BENCH_FIXTURE")?;
    if configured != directory || std::env::var_os("ACACIA_BENCH_RUN").is_none() {
        return Err(
            "run requires the registry's prepared fixture and execution environment".into(),
        );
    }
    if let Some(argument) = args.next() {
        return Err(format!("unexpected run argument {argument}"));
    }
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return Err("no GPU adapter to draw the editor with".into());
    };
    acacia_benchmark_support::record_context("gpu-adapter", &format!("{:?}", gpu.adapter_info()));
    let report = Report::measure(&gpu, None, &Scenario::ALL, FRAMES);
    print!("{}", report.table());
    for scenario in &report.scenarios {
        set_case(&format!("editor.perf.{}", scenario.name));
        record_measurement("nanoseconds", scenario.frame_us.p99 * 1_000.0);
        for (statistic, microseconds) in [
            ("mean", scenario.frame_us.mean),
            ("p50", scenario.frame_us.p50),
            ("p90", scenario.frame_us.p90),
            ("stdev", scenario.frame_us.stdev),
            ("worst-after-settle", scenario.frame_us.worst_after_settle),
            ("phase.update", scenario.phase_mean_us.update),
            ("phase.style", scenario.phase_mean_us.style),
            ("phase.layout", scenario.phase_mean_us.layout),
            ("phase.paint", scenario.phase_mean_us.paint),
            ("phase.present", scenario.phase_mean_us.present),
        ] {
            set_case(&format!("editor.perf.{}.{}", scenario.name, statistic));
            record_measurement("nanoseconds", microseconds * 1_000.0);
        }
        set_case(&format!("editor.perf.{}.frames", scenario.name));
        record_measurement("count", scenario.frames as f64);
        use acacia_ui_mount::test_support::Work;
        let mut counters = scenario.counters.clone();
        for work in [
            Work::Scaffold,
            Work::LayoutNode(0),
            Work::Style(0),
            Work::Layout(0),
            Work::Shape(0),
            Work::Structure(0),
            Work::Children(0),
            Work::InlineKey(0),
            Work::Placement(0),
            Work::StructuralProbe(0),
        ] {
            counters.entry(work.counter().into()).or_default();
        }
        counters.entry("style.match_attempts".into()).or_default();
        for (counter, count) in counters {
            set_case(&format!("editor.perf.{}.{}", scenario.name, counter));
            record_measurement("count", count as f64);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    crate::initialize_editor_registry();
    match execute(std::env::args().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("editor-perf: {error}\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_editor_app::register(&mut registry);
        acacia_editor_ui::register(&mut registry);
        acacia_ui_editor::register(&mut registry);
        acacia_rendering_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
