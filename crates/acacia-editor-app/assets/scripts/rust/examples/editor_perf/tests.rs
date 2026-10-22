//! The editor-perf harness's own tests: every scenario runs and is
//! measured, the shell really draws into the offscreen target and leaves
//! the machine's user state out, a compare flags what moved, and the UI's
//! work counters match the checked-in baseline. They share the harness's
//! modules with its binary, whose options and output half is dead here.

mod compare;
mod gate;
mod measure;
#[allow(dead_code)]
mod report;
mod rig;
#[allow(dead_code)]
mod scenarios;
#[path = "../../../../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::OnceLock;

use acacia_gpu::TextureStore;
use acacia_render::FrameTarget;
use acacia_ui::UiDocumentStore;
use acacia_ui_layout::DirtyFlags;

use crate::gate::Baseline;
use crate::measure::{Phases, Stats};
use crate::report::{Report, ScenarioReport};
use crate::rig::{Rig, HEIGHT, WIDTH};
use crate::scenarios::Scenario;

/// Enough frames for every scenario's script, few enough for a debug build.
const FRAMES: usize = 40;

/// The counters the harness's run over the fixture did, as of the last
/// intended change to the editor's UI work.
const BASELINE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/editor_perf/baseline.json"
);

/// Set to write the run's counters over the checked-in baseline.
const UPDATE_BASELINE: &str = "ACACIA_UPDATE_EDITOR_PERF_BASELINE";

/// The harness's run of every scenario over the fixture, shared by the
/// tests that read it; none without a GPU adapter.
fn fixture_report() -> Option<&'static Report> {
    static REPORT: OnceLock<Option<Report>> = OnceLock::new();
    REPORT
        .get_or_init(|| {
            let gpu = acacia_gpu_test_support::linked_gpu()?;
            Some(Report::measure(&gpu, None, &Scenario::ALL, FRAMES))
        })
        .as_ref()
}

#[test]
fn every_scenario_measures_frames_on_the_offscreen_target() {
    let Some(report) = fixture_report() else {
        return;
    };
    let names: Vec<&str> = report.scenarios.iter().map(|s| s.name.as_str()).collect();
    let all: Vec<&str> = Scenario::ALL.iter().map(|s| s.name()).collect();
    assert_eq!(names, all, "the report lists every scenario");
    for scenario in &report.scenarios {
        let name = &scenario.name;
        assert_eq!(scenario.frames, FRAMES, "{name} ran every frame");
        assert!(scenario.frame_us.p50 > 0.0, "{name} timed its frames");
        let phases = scenario.phase_mean_us;
        assert!(phases.style > 0.0, "{name} timed style: {phases:?}");
        assert!(phases.layout > 0.0, "{name} timed layout: {phases:?}");
        assert!(phases.paint > 0.0, "{name} timed paint: {phases:?}");
        assert!(phases.present > 0.0, "{name} timed present: {phases:?}");
    }
}

#[test]
fn the_shell_draws_into_the_offscreen_target() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut rig = Rig::open(None, &gpu);
    for _ in 0..3 {
        support::host_frame(&mut rig.app);
    }
    let pixels = {
        let world = &rig.app.world;
        let target = world.resource::<FrameTarget>();
        assert_eq!((target.width, target.height), (WIDTH, HEIGHT));
        let textures = world.resource::<TextureStore>();
        let texture = textures
            .texture(target.texture)
            .expect("the frame target has a texture");
        pollster::block_on(acacia_gpu::read_texture_rgba8(&gpu, texture, WIDTH, HEIGHT))
    };
    rig.close();
    let colors: BTreeSet<&[u8; 4]> = pixels.as_chunks::<4>().0.iter().collect();
    assert!(
        colors.len() > 16,
        "the shell's panels and text fill the target, not one clear color: {} colors",
        colors.len()
    );
}

/// The File menu lists the recent projects of the user state on the
/// machine, which differ from one machine to the next; the measured shell
/// lists none of them, so its counters are the same everywhere.
#[test]
fn the_shell_lists_none_of_the_users_recent_projects() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut rig = Rig::open(None, &gpu);
    support::host_frame(&mut rig.app);
    let recents = rig
        .thread
        .handle()
        .with_session(|session| session.recent_projects().len());
    rig.close();
    assert_eq!(recents, Some(0), "the shell's recent projects");
}

#[test]
fn the_counters_match_the_checked_in_baseline() {
    let Some(report) = fixture_report() else {
        return;
    };
    let path = Path::new(BASELINE);
    if std::env::var_os(UPDATE_BASELINE).is_some() {
        Baseline::of(report, FRAMES)
            .write(path)
            .expect("the baseline is written");
        return;
    }
    let baseline = Baseline::read(path).expect("the checked-in baseline reads");
    let listed: Vec<&str> = baseline.scenarios.keys().map(String::as_str).collect();
    let all: BTreeSet<&str> = Scenario::ALL.iter().map(|s| s.name()).collect();
    assert_eq!(
        listed,
        all.into_iter().collect::<Vec<_>>(),
        "the baseline lists every scenario"
    );
    let failures: Vec<String> = report
        .scenarios
        .iter()
        .flat_map(|scenario| baseline.gate(scenario))
        .collect();
    assert!(
        failures.is_empty(),
        "the editor's UI did other work than the baseline records; for an \
         intended change, rerun gpu.editor-perf with {UPDATE_BASELINE}=1:\n{}",
        failures.join("\n")
    );
}

#[test]
fn an_extra_style_pass_fails_the_counter_gate() {
    let Some(report) = fixture_report() else {
        return;
    };
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let baseline = Baseline::of(report, FRAMES);
    let mut rig = Rig::open(None, &gpu);
    let canvas = rig.canvas;
    let measured = scenarios::measure(&mut rig, Scenario::Idle, FRAMES, &mut |app| {
        app.world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .expect("the shell is mounted")
            .mark_all_dirty(DirtyFlags::STYLE_DIRTY);
    });
    rig.close();
    let failures = baseline.gate(&ScenarioReport::of(Scenario::Idle, measured));
    assert!(
        failures
            .iter()
            .any(|failure| failure.starts_with("idle ui.style:")),
        "restyling every node each frame fails the gate on ui.style: {failures:?}"
    );
}

/// A report of one idle scenario with `p50` microsecond frames and the
/// given counters.
fn idle_report(p50: f64, counters: &[(&str, u64)]) -> Report {
    Report {
        tool: "editor-perf".to_owned(),
        profile: "release".to_owned(),
        os: "linux".to_owned(),
        backend: "Vulkan".to_owned(),
        adapter: "software".to_owned(),
        project: "fixture".to_owned(),
        settle: 10,
        scenarios: vec![ScenarioReport {
            name: "idle".to_owned(),
            frames: FRAMES,
            frame_us: Stats {
                p50,
                stdev: 100.0,
                ..Stats::default()
            },
            phase_mean_us: Phases::default(),
            counters: counters
                .iter()
                .map(|&(name, count)| (name.to_owned(), count))
                .collect::<BTreeMap<_, _>>(),
        }],
    }
}

#[test]
fn compare_flags_a_changed_counter() {
    let before = idle_report(1_000.0, &[("ui.layout", 7), ("ui.style", 0)]);
    let after = idle_report(1_050.0, &[("ui.layout", 7), ("ui.style", 3)]);
    let rows = compare::compare(&before, &after);
    let flagged: Vec<&str> = rows
        .iter()
        .filter(|row| row.flagged)
        .map(|row| row.measure.as_str())
        .collect();
    assert_eq!(
        flagged,
        ["ui.style"],
        "only the counter that moved is flagged; the frame time moved \
         within its spread"
    );
    let style = rows
        .iter()
        .find(|row| row.measure == "ui.style")
        .expect("the compare has the counter");
    assert_eq!(
        (
            style.before.as_str(),
            style.after.as_str(),
            style.change.as_str()
        ),
        ("0", "3", "+3")
    );
    let table = compare::render(&before, &after, &rows);
    assert!(
        table
            .lines()
            .any(|line| line.starts_with('!') && line.contains("ui.style")),
        "the table marks the moved counter:\n{table}"
    );
    assert!(
        table.ends_with(&format!("1 flagged of {} rows\n", rows.len())),
        "the table counts what moved:\n{table}"
    );
}

#[test]
fn compare_flags_a_frame_time_past_its_spread() {
    let before = idle_report(1_000.0, &[]);
    let after = idle_report(1_250.0, &[]);
    let flagged: Vec<String> = compare::compare(&before, &after)
        .into_iter()
        .filter(|row| row.flagged)
        .map(|row| row.measure)
        .collect();
    assert_eq!(flagged, ["p50 ms"]);
}
