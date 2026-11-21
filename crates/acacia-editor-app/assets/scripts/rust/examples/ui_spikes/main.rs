//! The orbit-to-Profiler session of the editor's worst-frame recheck, driven
//! through the headless editor driver and the benchmark registry.
//!
//! The session is the release harness's: the Camera selected, the Profiler
//! recording while hidden until the shell is warm, then shown, and the
//! pointer over the Hierarchy, the Inspector and the scene view, an Alt drag
//! that orbits the scene camera, its release with the jump back to the
//! Hierarchy, and the Profiler window that follows. Every frame moves the
//! pointer once and times the frame the host runs for it. The Profiler
//! receives each timed frame as the capture the session thread sends the
//! panel, with one fixed-shape detail, since the headless driver draws no
//! scene frames of its own to capture.
//!
//! `ACACIA_UI_SPIKES_PROJECT` stages that project during preparation; the
//! benchmark runs the staged project at full length; `ACACIA_UI_SPIKES_REPORT` names a file that gets
//! one JSON line per window. The correctness check uses shorter windows on
//! a new project and checks that every window drives what it names.

#[cfg(test)]
use crate::support;
#[cfg(not(test))]
#[allow(dead_code)]
#[path = "../../../../../src/tests/editor_driver.rs"]
mod support;

#[cfg_attr(test, allow(dead_code))]
#[path = "../editor_fixture/mod.rs"]
mod fixture;

use acacia_app::App;
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_host::{render_coordinator::tick::ProfilerPanelUpdate, viewport_input::DragMode};
use acacia_editor_ui::{dock::EditorDock, profiler::EditorProfiler};
use acacia_profiler::{
    FrameDetail, FrameSummary, PhaseTimings, ProfilerSnapshot, SpanRecord, SystemTiming,
};
use acacia_ui::{UiCollectionId, UiDocumentStore};
use acacia_window::{PRIMARY_WINDOW_ID, WindowEvent, WindowEventKind, WindowInputFrames};
use std::time::Instant;
use support::{host_frame, run_until_idle, service_fixture_with};

/// Frames dropped from the front of a window, which settle the move into it.
/// The transition keeps them: they are what it measures.
const SETTLE: usize = 5;
/// The frames the profiler's ring holds, and so the bars the panel shows.
const HISTORY: usize = 600;
/// A frame over this many milliseconds counts as a spike.
const SPIKE_MS: f64 = 100.0;
/// Update frames the shell runs with the Profiler hidden before it is shown,
/// as the release harness warms it.
const WARM_FRAMES: usize = 600;

#[derive(Clone, Copy)]
enum Target {
    Hierarchy,
    Inspector,
    Scene,
}

impl Target {
    fn element(self) -> &'static str {
        match self {
            Target::Hierarchy => "hierarchy",
            Target::Inspector => "inspector-fields",
            Target::Scene => "world-input",
        }
    }
}

/// The measured windows in order: each one's name, where the pointer moves
/// and its frames at full length, about what the release harness's windows
/// held: 10 s each, 3 s for the transition and 20 s for the Profiler.
const WINDOWS: [(&str, Target, usize); 6] = [
    ("hierarchy", Target::Hierarchy, 150),
    ("inspector", Target::Inspector, 150),
    ("scene", Target::Scene, 150),
    ("orbit", Target::Scene, 150),
    ("transition", Target::Hierarchy, 45),
    ("profiler", Target::Hierarchy, 300),
];

/// What one window measured, in milliseconds per frame.
#[derive(serde::Serialize)]
struct WindowReport {
    window: &'static str,
    frames: usize,
    mean_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    max_ms: f64,
    over_100ms: usize,
}

impl WindowReport {
    fn of(window: &'static str, frames_ms: &[f64]) -> Self {
        let mut sorted = frames_ms.to_vec();
        sorted.sort_by(f64::total_cmp);
        // Nearest rank: the smallest frame at least `p` of the window reach.
        let rank = |p: f64| {
            let index = (p * sorted.len() as f64).ceil() as usize;
            sorted.get(index.max(1) - 1).copied().unwrap_or(0.0)
        };
        Self {
            window,
            frames: sorted.len(),
            mean_ms: sorted.iter().sum::<f64>() / sorted.len().max(1) as f64,
            p95_ms: rank(0.95),
            p99_ms: rank(0.99),
            max_ms: sorted.last().copied().unwrap_or(0.0),
            over_100ms: sorted.iter().filter(|ms| **ms > SPIKE_MS).count(),
        }
    }
}

struct Session {
    app: App,
    thread: SessionThread,
    canvas: acacia_core::Entity,
    /// The frames the profiler captured, oldest first.
    captured: std::collections::VecDeque<FrameSummary>,
    next_frame: u64,
    profiler_shown: bool,
    /// The correctness fixture shortens each window by this divisor.
    divisor: usize,
}

impl Session {
    fn point(&self, target: Target, frame: usize) -> [f32; 2] {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store
            .get(self.canvas)
            .expect("the editor document is mounted");
        let element = document
            .element_handle(target.element())
            .expect("the interaction target exists");
        let rect = acacia_ui::presentation_element_rect(&self.app.world, document, element)
            .expect("the interaction target has a layout");
        let [x, y] = [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ];
        // The release harness's motion: +-3 px around the point, one step a frame.
        [x + (frame % 7) as f32 - 3.0, y]
    }

    fn keys(&mut self, edges: &[(&str, bool)]) {
        let frames = self.app.world.resource_mut::<WindowInputFrames>();
        for (key, pressed) in edges {
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{key}"),
                    pressed: *pressed,
                },
            });
        }
    }

    /// Run one frame with the pointer at `position` holding `buttons`, after
    /// the key edges `keys`, and return how long the host took for it.
    fn frame(
        &mut self,
        position: [f32; 2],
        buttons: &[&str],
        keys: &[(&str, bool)],
        measured: bool,
    ) -> f64 {
        self.app
            .world
            .resource_mut::<WindowInputFrames>()
            .begin_frame();
        self.keys(keys);
        self.app
            .world
            .resource_mut::<WindowInputFrames>()
            .drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
        let elapsed = if measured {
            let start = Instant::now();
            host_frame(&mut self.app);
            start.elapsed().as_secs_f64() * 1000.0
        } else {
            host_frame(&mut self.app);
            f64::from(support::FRAME_SECS) * 1000.0
        };
        self.capture(elapsed);
        elapsed
    }

    /// Record the frame as the profiler does and, while the panel shows,
    /// send it the capture the way the session thread does each frame.
    fn capture(&mut self, elapsed_ms: f64) {
        if self.captured.len() == HISTORY {
            self.captured.pop_front();
        }
        let total_us = elapsed_ms * 1000.0;
        self.captured.push_back(FrameSummary {
            frame_number: self.next_frame,
            total_us,
        });
        self.next_frame += 1;
        if !self.profiler_shown {
            return;
        }
        let snapshot = ProfilerSnapshot {
            summaries: self.captured.iter().cloned().collect(),
            selected_detail: Some(detail(self.next_frame - 1, total_us)),
        };
        self.app
            .world
            .resource_mut::<EditorProfiler>()
            .receive(ProfilerPanelUpdate {
                snapshot,
                follow_live: true,
                enabled: true,
            });
    }

    fn show_profiler(&mut self, shown: bool) {
        let frame = self
            .app
            .world
            .resource_mut::<EditorDock>()
            .frames
            .get_mut(&0)
            .unwrap();
        let leaf = frame
            .leaves
            .iter_mut()
            .find(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == "profiler"))
            .expect("the dock holds the Profiler");
        leaf.selected_panel = if shown {
            "profiler".to_owned()
        } else {
            leaf.tabs
                .iter()
                .find(|tab| tab.panel_id != "profiler")
                .expect("the Profiler shares its leaf")
                .panel_id
                .clone()
        };
        self.profiler_shown = shown;
        run_until_idle(&mut self.app);
    }

    fn drag_mode(&self) -> Option<DragMode> {
        self.thread
            .handle()
            .with_services(|services| services.viewport_input().borrow().drag_mode())
            .unwrap()
    }

    fn frames(&self, full: usize) -> usize {
        (full / self.divisor).max(SETTLE + 2)
    }
}

/// One frame's detail as the panel lists it: a fixed number of systems and
/// nested spans that share the frame's time.
fn detail(frame_number: u64, total_us: f64) -> FrameDetail {
    const SYSTEMS: usize = 48;
    const SPANS: usize = 96;
    let phases = [
        "EarlyUpdate",
        "Update",
        "LateUpdate",
        "PreRender",
        "Render",
        "PostRender",
    ];
    FrameDetail {
        frame_number,
        total_us,
        phases: PhaseTimings::default(),
        systems: (0..SYSTEMS)
            .map(|index| SystemTiming {
                name: format!("system {index}"),
                phase: phases[index % phases.len()].into(),
                duration_us: total_us / SYSTEMS as f64,
                thread_index: 0,
            })
            .collect(),
        spans: (0..SPANS)
            .map(|index| SpanRecord {
                name: format!("span {index}"),
                depth: (index % 4) as u32,
                start_us: total_us * index as f64 / SPANS as f64,
                duration_us: total_us / SPANS as f64,
                thread_id: 0,
            })
            .collect(),
        gpu_passes: vec![],
    }
}

fn fixture_session(project: &std::path::Path) -> acacia_editor::session::EditorSession {
    let (mut session, _) =
        acacia_editor::session::EditorSession::create_project(project, None).unwrap();
    assert!(session.new_world(None).is_success());
    for _ in 0..4 {
        assert!(session.create_node().is_success());
    }
    session
}

#[cfg(not(test))]
fn prepare(destination: &std::path::Path) -> Result<(), String> {
    if std::env::var_os("ACACIA_BENCH_RUN").is_some()
        || !destination.is_absolute()
        || destination.exists()
    {
        return Err("ui-spikes preparation requires a fresh absolute directory".into());
    }
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    support::prepare_document(destination)?;
    let project = destination.join("project");
    if let Some(source) =
        std::env::var_os("ACACIA_UI_SPIKES_PROJECT").filter(|value| !value.is_empty())
    {
        fixture::stage_project(std::path::Path::new(&source), &project)?;
    } else {
        let mut session = fixture_session(&project);
        let world = session
            .world_document_path()
            .ok_or("the spikes fixture has no world")?
            .to_owned();
        let saved = session.save_world();
        if !saved.is_success() {
            return Err(format!("save the spikes fixture world: {saved:?}"));
        }
        drop(session);
        let manifest = project.join("acacia.toml");
        let mut document = std::fs::read_to_string(&manifest)
            .map_err(|error| error.to_string())?
            .parse::<toml_edit::DocumentMut>()
            .map_err(|error| error.to_string())?;
        document["build"]["startup_world"] = toml_edit::value(world);
        std::fs::write(manifest, document.to_string()).map_err(|error| error.to_string())?;
        fixture::prepare_project(&project)?;
    }
    Ok(())
}

/// Open the prepared benchmark project or the correctness fixture.
fn open(project: Option<&std::path::Path>, temp: &std::path::Path, measured: bool) -> Session {
    let session = match project {
        Some(root) => {
            if measured {
                fixture::require_project(root).expect("the benchmark project was prepared");
            }
            acacia_editor_host::project_init::open_project(root)
                .unwrap()
                .1
        }
        None => fixture_session(&temp.join("spikes")),
    };
    let (app, thread, canvas) = service_fixture_with(session);
    Session {
        app,
        thread,
        canvas,
        captured: Default::default(),
        next_frame: 0,
        profiler_shown: false,
        divisor: if measured { 1 } else { 15 },
    }
}

/// Select the Camera, as the release harness does, or the first node of a
/// world without one.
fn select_camera(session: &mut Session) {
    let nodes = session.thread.handle().read().snapshot.nodes.clone();
    let node = nodes
        .iter()
        .find(|node| node.name.contains("Camera"))
        .or(nodes.first())
        .expect("the world has a node")
        .id
        .clone();
    assert!(
        session
            .thread
            .handle()
            .command(move |editor| editor.select_node(&node))
            .is_some_and(|result| result.is_success())
    );
    run_until_idle(&mut session.app);
}

fn run(session: &mut Session, measured: bool) -> Vec<WindowReport> {
    select_camera(session);
    session.show_profiler(false);
    let warm = (WARM_FRAMES / session.divisor).max(1);
    for frame in 0..warm {
        let point = session.point(Target::Hierarchy, frame);
        session.frame(point, &[], &[], measured);
    }
    session.show_profiler(true);
    let mut reports = Vec::new();
    for (name, target, full) in WINDOWS {
        let orbit = name == "orbit";
        let transition = name == "transition";
        if orbit {
            // Hold Alt and press on the scene view before the window starts,
            // as the release harness does.
            let point = session.point(target, 0);
            session.frame(point, &["LeftButton"], &[("AltLeft", true)], measured);
        }
        let held: &[&str] = if orbit { &["LeftButton"] } else { &[] };
        let frames_ms: Vec<f64> = (0..session.frames(full))
            .map(|frame| {
                if transition && frame == 0 {
                    // The transition opens with the orbit's release where it
                    // ended.
                    let point = session.point(Target::Scene, 0);
                    session.frame(point, held, &[("AltLeft", false)], measured)
                } else {
                    let point = session.point(target, frame);
                    session.frame(point, held, &[], measured)
                }
            })
            .collect();
        if orbit {
            assert_eq!(
                session.drag_mode(),
                Some(DragMode::Orbit),
                "the orbit window drags an orbit"
            );
        }
        if transition {
            assert_eq!(
                session.drag_mode(),
                None,
                "the transition releases the orbit"
            );
        }
        let settle = if transition { 0 } else { SETTLE };
        reports.push(WindowReport::of(name, &frames_ms[settle..]));
    }
    reports
}

fn exercise(project: Option<&std::path::Path>, measured: bool) -> Vec<WindowReport> {
    let temp = tempfile::tempdir().unwrap();
    let mut session = open(project, temp.path(), measured);
    let reports = run(&mut session, measured);
    {
        let store = session.app.world.resource::<UiDocumentStore>();
        let document = store
            .get(session.canvas)
            .expect("the editor document is mounted");
        let rows = acacia_ui::presentation_collection(
            document,
            UiCollectionId::from_name("profiler-frames"),
        )
        .expect("the Profiler frame collection exists");
        assert!(!rows.is_empty(), "the Profiler shows the captured frames");
    }
    let names: Vec<_> = reports.iter().map(|report| report.window).collect();
    assert_eq!(names, WINDOWS.map(|(name, _, _)| name));
    session.app.shutdown().unwrap();
    session.thread.stop().unwrap();
    reports
}

pub fn check() {
    exercise(None, false);
}

#[cfg(not(test))]
fn main() -> Result<(), String> {
    use std::io::Write;

    let mut arguments = std::env::args_os().skip(1);
    let action = arguments.next().ok_or("missing action")?;
    if action == "prepare" {
        let root = std::path::PathBuf::from(arguments.next().ok_or("missing engine root")?);
        let destination =
            std::path::PathBuf::from(arguments.next().ok_or("missing fixture directory")?);
        if !root.is_dir() || arguments.next().is_some() {
            return Err("prepare requires the engine root and fixture directory".into());
        }
        return prepare(&destination);
    }
    if action != "run" {
        return Err("usage: ui-spikes prepare ROOT DEST | run DEST".into());
    }
    let directory = std::path::PathBuf::from(
        arguments
            .next()
            .ok_or("missing prepared fixture directory")?,
    );
    let configured = std::env::var_os("ACACIA_BENCH_FIXTURE")
        .map(std::path::PathBuf::from)
        .ok_or("the benchmark registry must provide ACACIA_BENCH_FIXTURE")?;
    if arguments.next().is_some()
        || configured != directory
        || std::env::var_os("ACACIA_BENCH_RUN").is_none()
        || !directory.join("editor.acaciaui").is_file()
    {
        return Err(
            "run requires the registry's prepared fixture and execution environment".into(),
        );
    }
    let project = directory.join("project");
    fixture::require_project(&project)?;
    let reports = exercise(Some(&project), true);
    println!(
        "{:<11} {:>6} {:>9} {:>9} {:>9} {:>9} {:>6}",
        "window", "frames", "mean ms", "p95 ms", "p99 ms", "max ms", ">100"
    );
    for report in &reports {
        println!(
            "{:<11} {:>6} {:>9.2} {:>9.2} {:>9.2} {:>9.2} {:>6}",
            report.window,
            report.frames,
            report.mean_ms,
            report.p95_ms,
            report.p99_ms,
            report.max_ms,
            report.over_100ms
        );
    }
    if let Some(path) =
        std::env::var_os("ACACIA_UI_SPIKES_REPORT").filter(|value| !value.is_empty())
    {
        let lines: String = reports
            .iter()
            .map(|report| serde_json::to_string(report).unwrap() + "\n")
            .collect();
        std::fs::write(path, lines).unwrap();
    }
    if let Some(path) = std::env::var_os("ACACIA_BENCH_OUTPUT") {
        let mut output = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("open benchmark output");
        let mut emit = |case: String, metric: &str, value: f64| {
            let row = serde_json::json!({
                "case": case,
                "metric": metric,
                "value": value,
            });
            writeln!(output, "{row}").expect("write benchmark measurement");
        };
        for report in reports {
            let case = format!("editor.spikes.{}", report.window);
            emit(case.clone(), "nanoseconds", report.p95_ms * 1_000_000.0);
            for (statistic, milliseconds) in [
                ("mean", report.mean_ms),
                ("p99", report.p99_ms),
                ("max", report.max_ms),
            ] {
                emit(
                    format!("{case}.{statistic}"),
                    "nanoseconds",
                    milliseconds * 1_000_000.0,
                );
            }
            emit(
                format!("{case}.over-100ms"),
                "count",
                report.over_100ms as f64,
            );
            emit(format!("{case}.frames"), "count", report.frames as f64);
        }
    }
    Ok(())
}
