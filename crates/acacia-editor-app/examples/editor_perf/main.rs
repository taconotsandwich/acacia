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
#[path = "../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;

use acacia_core::engine::EntityBits;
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
        return Err("run requires the registry's prepared fixture and execution environment".into());
    }
    if let Some(argument) = args.next() {
        return Err(format!("unexpected run argument {argument}"));
    }
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return Err("no GPU adapter to draw the editor with".into());
    };
    acacia_benchmark_support::record_context(
        "gpu-adapter",
        &acacia_gpu::test_helpers::GpuFacts::from_device(&gpu).evidence_line(),
    );
    let report = Report::measure(&gpu, None, &Scenario::ALL, FRAMES);
    print!("{}", report.table());
    if let Some(output) = std::env::var_os("ACACIA_BENCH_OUTPUT") {
        let json = serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?;
        std::fs::write(PathBuf::from(output).with_file_name("report.json"), json + "\n")
            .map_err(|error| error.to_string())?;
    }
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
        use acacia_core::Entity;
        use acacia_ui_mount::test_support::Work;
        let mut counters = scenario.counters.clone();
        for work in [
            Work::Scaffold,
            Work::LayoutNode(Entity::PLACEHOLDER),
            Work::Style(Entity::PLACEHOLDER),
            Work::Layout(Entity::PLACEHOLDER),
            Work::Shape(Entity::PLACEHOLDER),
            Work::Structure(Entity::PLACEHOLDER),
            Work::Children(Entity::PLACEHOLDER),
            Work::InlineKey(Entity::PLACEHOLDER),
            Work::Placement(Entity::PLACEHOLDER),
            Work::StructuralProbe(Entity::PLACEHOLDER),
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
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_editor_app::register(registry);
        acacia_editor_ui::register(registry);
        acacia_ui_editor::register(registry);
        acacia_rendering_editor::register(registry);
    });
}
