//! The editor-perf harness's correctness checks: every scenario drives its
//! interactions and counters, the shell draws offscreen, and the fixture
//! leaves the machine's user state out. Measurements use the registry.

mod measure;
#[allow(dead_code)]
mod report;
mod rig;
#[allow(dead_code)]
mod scenarios;
#[path = "../../../../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;

use std::collections::BTreeSet;
use std::sync::OnceLock;

use acacia_gpu::TextureStore;
use acacia_render::FrameTarget;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_mount::UiDocumentStore;

use crate::report::{Report, ScenarioReport};
use crate::rig::{HEIGHT, Rig, WIDTH};
use crate::scenarios::Scenario;

/// Enough frames for every scenario's script, few enough for a debug build.
const FRAMES: usize = 40;

/// The untimed fixture run, shared by the checks that read it.
fn fixture_report() -> Option<&'static Report> {
    static REPORT: OnceLock<Option<Report>> = OnceLock::new();
    REPORT
        .get_or_init(|| {
            let gpu = acacia_gpu_test_support::linked_gpu()?;
            Some(Report::exercise(&gpu, None, &Scenario::ALL, FRAMES))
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
        if name == Scenario::Idle.name() {
            assert!(
                scenario.counters.is_empty(),
                "the idle shell leaves its settled UI alone: {:?}",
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
        app.world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .expect("the shell is mounted")
            .mark_all_dirty(DirtyFlags::STYLE_DIRTY);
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
