//! The orbit-to-Profiler session of the editor's worst-frame recheck, driven
//! through the headless editor driver; `just ui-spikes` runs it.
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
//! `ACACIA_UI_SPIKES_PROJECT` opens that project read-only and runs the
//! windows at full length; `ACACIA_UI_SPIKES_REPORT` names a file that gets
//! one JSON line per window. Without a project the session runs short on a
//! new one, which checks that every window drives what it names.

use super::activity::rows;
use super::*;
use acacia_editor_host::{render_coordinator::tick::ProfilerPanelUpdate, viewport_input::DragMode};
use acacia_editor_ui::{dock::EditorDock, profiler::EditorProfiler};
use acacia_profiler::{
    FrameDetail, FrameSummary, PhaseTimings, ProfilerSnapshot, SpanRecord, SystemTiming,
};
use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames};
use std::time::Instant;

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
    /// Frames are shortened by this divisor without a project.
    divisor: usize,
}

impl Session {
    fn point(&self, target: Target, frame: usize) -> [f32; 2] {
        let [x, y] = menus::point(&self.app, self.canvas, target.element(), None);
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
    fn frame(&mut self, position: [f32; 2], buttons: &[&str], keys: &[(&str, bool)]) -> f64 {
        self.app
            .world
            .resource_mut::<WindowInputFrames>()
            .begin_frame();
        self.keys(keys);
        self.app
            .world
            .resource_mut::<WindowInputFrames>()
            .drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
        let start = Instant::now();
        host_frame(&mut self.app);
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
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

/// The session's editor: the project at `ACACIA_UI_SPIKES_PROJECT`, opened
/// read-only, or a new project with a few nodes.
fn open(project: Option<&std::path::Path>, temp: &std::path::Path) -> Session {
    let session = match project {
        Some(root) => {
            acacia_editor_host::project_init::open_project(root)
                .unwrap()
                .1
        }
        None => {
            let (mut session, _) =
                acacia_editor::session::EditorSession::create_project(temp.join("spikes"), None)
                    .unwrap();
            assert!(session.new_world(None).is_success());
            for _ in 0..4 {
                assert!(session.create_node().is_success());
            }
            session
        }
    };
    let (app, thread, canvas) = service_fixture_with(session);
    Session {
        app,
        thread,
        canvas,
        captured: Default::default(),
        next_frame: 0,
        profiler_shown: false,
        divisor: if project.is_some() { 1 } else { 15 },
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

fn run(session: &mut Session) -> Vec<WindowReport> {
    select_camera(session);
    session.show_profiler(false);
    let warm = (WARM_FRAMES / session.divisor).max(1);
    for frame in 0..warm {
        let point = session.point(Target::Hierarchy, frame);
        session.frame(point, &[], &[]);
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
            session.frame(point, &["LeftButton"], &[("AltLeft", true)]);
        }
        let held: &[&str] = if orbit { &["LeftButton"] } else { &[] };
        let frames_ms: Vec<f64> = (0..session.frames(full))
            .map(|frame| {
                if transition && frame == 0 {
                    // The transition opens with the orbit's release where it
                    // ended.
                    let point = session.point(Target::Scene, 0);
                    session.frame(point, held, &[("AltLeft", false)])
                } else {
                    let point = session.point(target, frame);
                    session.frame(point, held, &[])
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

#[test]
fn the_orbit_to_profiler_session_times_every_window() {
    let project = std::env::var_os("ACACIA_UI_SPIKES_PROJECT")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from);
    let temp = tempfile::tempdir().unwrap();
    let mut session = open(project.as_deref(), temp.path());
    let reports = run(&mut session);
    assert!(
        !rows(&session.app, session.canvas, "profiler-frames").is_empty(),
        "the Profiler shows the captured frames"
    );
    let names: Vec<_> = reports.iter().map(|report| report.window).collect();
    assert_eq!(names, WINDOWS.map(|(name, _, _)| name));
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
    session.app.shutdown().unwrap();
    session.thread.stop().unwrap();
}
