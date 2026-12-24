//! The editor-perf harness's correctness checks: every scenario drives its
//! interactions and counters, the shell draws offscreen, and the fixture
//! leaves the machine's user state out. Measurements use the registry.

mod measure;
#[allow(dead_code)]
mod report;
mod rig;
#[allow(dead_code)]
mod scenarios;
#[path = "../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use acacia_ecs::{FrameTimingData, SystemTimingEntry};
use acacia_gpu::TextureStore;
use acacia_render::FrameTarget;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_mount::UIDocumentStore;

use crate::measure::{Frame, FrameTotal, SETTLE, SystemStats};
use crate::report::{Report, ScenarioReport, TOP_SYSTEMS};
use crate::rig::{HEIGHT, Rig, WIDTH};
use crate::scenarios::{Measured, Scenario};

/// Enough frames for every scenario's script, few enough for a debug build.
const FRAMES: usize = 40;

/// The measured fixture run, shared by the checks that read it.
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
fn every_scenario_exercises_frames_on_the_offscreen_target() {
    let Some(report) = fixture_report() else {
        return;
    };
    let names: Vec<&str> = report.scenarios.iter().map(|s| s.name.as_str()).collect();
    let all: Vec<&str> = Scenario::ALL.iter().map(|s| s.name()).collect();
    assert_eq!(names, all, "the report lists every scenario");
    for scenario in &report.scenarios {
        let name = &scenario.name;
        assert_eq!(scenario.frames, FRAMES, "{name} ran every frame");
        if [Scenario::Idle.name(), Scenario::Orbit.name()].contains(&name.as_str()) {
            assert!(
                scenario.counters.is_empty(),
                "{name} leaves the settled UI alone: {:?}",
                scenario.counters
            );
        } else {
            assert!(
                scenario.counters.values().any(|count| *count > 0),
                "{name} drives UI work"
            );
        }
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

/// The fixture excludes the user's recent projects from its File menu.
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
fn an_extra_style_pass_increases_the_observed_style_work() {
    let Some(report) = fixture_report() else {
        return;
    };
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let baseline = report
        .scenarios
        .iter()
        .find(|scenario| scenario.name == Scenario::Idle.name())
        .expect("the fixture exercised idle");
    let mut rig = Rig::open(None, &gpu);
    let canvas = rig.canvas;
    let exercised = scenarios::exercise(&mut rig, Scenario::Idle, FRAMES, &mut |app| {
        app.world.resource_scope::<UIDocumentStore, _>(|world, mut store| {
            store
                .get_mut(canvas)
                .expect("the shell is mounted")
                .mark_all_dirty(world, DirtyFlags::STYLE_DIRTY);
        });
    });
    rig.close();
    let current = ScenarioReport::of(Scenario::Idle, exercised);
    assert_eq!(current.frames, baseline.frames);
    let before = baseline.counters.get("ui.style").copied().unwrap_or(0);
    let after = current.counters.get("ui.style").copied().unwrap_or(0);
    assert!(
        after > before,
        "restyling every node each frame adds observed style work: before={before}, after={after}"
    );
}

#[test]
fn every_scenario_reports_system_and_frame_timings() {
    let Some(report) = fixture_report() else {
        return;
    };
    let json = serde_json::to_value(report).expect("the report serializes to JSON");
    let round_trip: Report = serde_json::from_value(json.clone()).expect("the report deserializes from JSON");
    assert_eq!(&round_trip, report, "the report round-trips through JSON");
    let table = report.table();
    for (scenario_index, scenario) in report.scenarios.iter().enumerate() {
        let name = &scenario.name;
        assert!(!scenario.systems.is_empty(), "{name} reports systems");
        assert_eq!(scenario.frame_totals.len(), FRAMES, "{name} keeps every frame total");
        for (index, frame) in scenario.frame_totals.iter().enumerate() {
            assert_eq!(frame.index, index, "{name} frame index matches position");
            assert!(frame.total_us > 0.0, "{name} frame {index} is timed");
        }
        let max_frame_us = scenario
            .frame_totals
            .iter()
            .map(|frame| frame.total_us)
            .fold(0.0, f64::max);
        for system in &scenario.systems {
            let stem = system.name.strip_suffix("::{{closure}}").unwrap_or(&system.name);
            assert!(
                !stem.is_empty() && !stem.contains("::") && stem != "{{closure}}",
                "{name} shortens system names and names closure owners: {system:?}"
            );
            assert!(!system.phase.is_empty(), "{name} records system phase: {system:?}");
            assert!(system.mean_us >= 0.0, "{name} system mean is non-negative: {system:?}");
            assert!(
                system.worst_us >= system.mean_us,
                "{name} worst single frame is at least the mean: {system:?}"
            );
            assert!(
                system.mean_us <= scenario.frame_us.mean,
                "{name} system mean fits in frame mean ({}): {system:?}",
                scenario.frame_us.mean,
            );
            assert!(
                system.worst_us <= max_frame_us,
                "{name} system worst single frame fits in largest frame total ({max_frame_us}): {system:?}",
            );
        }
        let has_lifecycle_closure = scenario
            .systems
            .iter()
            .any(|s| s.name == "install_lifecycle_systems::{{closure}}" && s.phase == "Update");
        assert!(
            has_lifecycle_closure,
            "{name} names the Update script runner closure: {:?}",
            scenario.systems,
        );
        for pair in scenario.systems.windows(2) {
            assert!(
                pair[0].mean_us >= pair[1].mean_us,
                "{name} systems are sorted by mean: {:?} before {:?}",
                pair[0],
                pair[1],
            );
        }
        let worst_after_settle = scenario
            .frame_totals
            .iter()
            .skip(SETTLE)
            .map(|frame| frame.total_us)
            .fold(0.0, f64::max);
        assert_eq!(
            worst_after_settle, scenario.frame_us.worst_after_settle,
            "{name} frame totals locate the worst settled frame"
        );
        assert_eq!(
            json["scenarios"][scenario_index]["systems"].as_array().map(Vec::len),
            Some(scenario.systems.len()),
            "{name} JSON serializes every system"
        );
        assert_eq!(
            json["scenarios"][scenario_index]["frame_totals"]
                .as_array()
                .map(Vec::len),
            Some(FRAMES),
            "{name} JSON serializes every frame total"
        );
        let shown = scenario.systems.len().min(TOP_SYSTEMS);
        assert!(
            table.contains(&format!("{name} (mean "))
                && table.contains(&format!("top {shown} of {} systems)", scenario.systems.len())),
            "the table prints {name}'s top-{shown} header:\n{table}"
        );
        assert!(
            table.contains(&scenario.systems[0].name),
            "the table lists {name}'s costliest system:\n{table}"
        );
    }
}

#[test]
fn system_timings_aggregate_short_names_phases_and_top_fifteen_table() {
    let entry = |name: &str, phase: &str, duration_us: f64| SystemTimingEntry {
        name: name.to_owned(),
        phase: phase.to_owned(),
        start_us: 0.0,
        duration_us,
        thread_index: 0,
        exclusive: true,
    };
    let mut first_entries = vec![
        entry(
            "acacia_ui_mount::systems::ui_event_dispatch_system",
            "LateUpdate",
            120.0,
        ),
        entry(
            "acacia_ui_mount::systems::ui_event_dispatch_system",
            "LateUpdate",
            180.0,
        ),
        entry("acacia_ui::plugin::ui_frame_context_system", "EarlyUpdate", 40.0),
        entry("acacia_ui::plugin::ui_frame_context_system", "LateUpdate", 80.0),
        entry(
            "acacia_runtime::rust_scripts::wiring::install_lifecycle_systems::{{closure}}",
            "Update",
            4_000.0,
        ),
        entry(
            "acacia_script_host::behavior::install::install_behavior_systems::{{closure}}",
            "Update",
            10.0,
        ),
    ];
    let mut second_entries = vec![
        entry(
            "acacia_ui_mount::systems::ui_event_dispatch_system",
            "LateUpdate",
            100.0,
        ),
        entry("acacia_ui::plugin::ui_frame_context_system", "LateUpdate", 60.0),
        entry("acacia_editor_ui::inspector::commit_field_system", "Update", 279_000.0),
        entry(
            "acacia_runtime::rust_scripts::wiring::install_lifecycle_systems::{{closure}}",
            "Update",
            5_000.0,
        ),
        entry(
            "acacia_script_host::behavior::install::install_behavior_systems::{{closure}}",
            "Update",
            20.0,
        ),
    ];
    for rank in 0..14 {
        let us = (rank + 1) as f64 * 100.0;
        let name = format!("acacia_test::extra_system_{rank:02}");
        first_entries.push(entry(&name, "Update", us));
        second_entries.push(entry(&name, "Update", us));
    }
    let frames = vec![
        Frame::from_timings(&FrameTimingData {
            total_us: 20_000.0,
            phase_us: [40.0, 0.0, 12_000.0, 380.0, 0.0, 0.0, 0.0],
            fixed_update_iterations: 0,
            system_timings: first_entries,
        }),
        Frame::from_timings(&FrameTimingData {
            total_us: 280_000.0,
            phase_us: [0.0, 0.0, 279_500.0, 160.0, 0.0, 0.0, 0.0],
            fixed_update_iterations: 0,
            system_timings: second_entries,
        }),
    ];
    let scenario = ScenarioReport::of(
        Scenario::Inspector,
        Measured {
            frames,
            counters: BTreeMap::new(),
        },
    );
    assert_eq!(scenario.systems.len(), 20);
    assert_eq!(
        scenario.systems[0],
        SystemStats {
            name: "commit_field_system".to_owned(),
            phase: "Update".to_owned(),
            mean_us: 139_500.0,
            worst_us: 279_000.0,
        }
    );
    assert_eq!(
        scenario.systems[1],
        SystemStats {
            name: "install_lifecycle_systems::{{closure}}".to_owned(),
            phase: "Update".to_owned(),
            mean_us: 4_500.0,
            worst_us: 5_000.0,
        }
    );
    assert_eq!(
        scenario.systems[19],
        SystemStats {
            name: "install_behavior_systems::{{closure}}".to_owned(),
            phase: "Update".to_owned(),
            mean_us: 15.0,
            worst_us: 20.0,
        }
    );
    let dispatch = scenario
        .systems
        .iter()
        .find(|system| system.name == "ui_event_dispatch_system")
        .expect("repeated system in one phase aggregates per frame");
    assert_eq!(
        dispatch,
        &SystemStats {
            name: "ui_event_dispatch_system".to_owned(),
            phase: "LateUpdate".to_owned(),
            mean_us: 200.0,
            worst_us: 300.0,
        }
    );
    let early_ctx = scenario
        .systems
        .iter()
        .find(|system| system.name == "ui_frame_context_system" && system.phase == "EarlyUpdate")
        .expect("EarlyUpdate context entry kept distinct from LateUpdate");
    assert_eq!((early_ctx.mean_us, early_ctx.worst_us), (20.0, 40.0));
    let late_ctx = scenario
        .systems
        .iter()
        .find(|system| system.name == "ui_frame_context_system" && system.phase == "LateUpdate")
        .expect("LateUpdate context entry kept distinct from EarlyUpdate");
    assert_eq!((late_ctx.mean_us, late_ctx.worst_us), (70.0, 80.0));
    assert_eq!(
        scenario.frame_totals,
        vec![
            FrameTotal {
                index: 0,
                total_us: 20_000.0,
            },
            FrameTotal {
                index: 1,
                total_us: 280_000.0,
            },
        ]
    );
    let report = Report {
        tool: "editor-perf".to_owned(),
        profile: "release".to_owned(),
        os: "linux".to_owned(),
        backend: "Vulkan".to_owned(),
        adapter: "hardware".to_owned(),
        project: "fixture".to_owned(),
        settle: SETTLE,
        scenarios: vec![scenario],
    };
    let json = serde_json::to_value(&report).expect("serialize synthetic report");
    assert_eq!(json["scenarios"][0]["frame_totals"][1]["index"], 1);
    assert_eq!(json["scenarios"][0]["frame_totals"][1]["total_us"], 280_000.0);
    assert_eq!(json["scenarios"][0]["systems"].as_array().map(Vec::len), Some(20));
    assert_eq!(
        json["scenarios"][0]["systems"][1]["name"],
        "install_lifecycle_systems::{{closure}}"
    );
    assert_eq!(
        json["scenarios"][0]["systems"][19]["name"],
        "install_behavior_systems::{{closure}}"
    );
    let table = report.table();
    assert!(
        table.contains("inspector (mean 150.00 ms, top 15 of 20 systems)"),
        "table header names shown and total systems:\n{table}"
    );
    assert!(
        table.contains("commit_field_system") && table.contains("93.0%"),
        "costliest system and its 93.0% share of the 150 ms mean frame appear:\n{table}"
    );
    assert!(
        table.contains("install_lifecycle_systems::{{closure}}") && table.contains("3.0%"),
        "closure system keeps its enclosing function name in the table:\n{table}"
    );
    assert!(
        table.contains("ui_event_dispatch_system")
            && !table.contains("extra_system_01")
            && !table.contains("extra_system_00")
            && !table.contains("install_behavior_systems::{{closure}}"),
        "only the 15 costliest systems appear in the table:\n{table}"
    );
}

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_editor_app::register(registry);
        acacia_editor_ui::register(registry);
        acacia_ui_editor::register(registry);
        acacia_rendering_editor::register(registry);
    });
}
