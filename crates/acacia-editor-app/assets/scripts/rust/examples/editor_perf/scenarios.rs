//! The scripted input of each scenario, and the frames it is measured over.
//!
//! Every frame is one host frame, whether or not the editor asked for it,
//! and the session thread answers what a frame sent before the next one
//! starts, so a scenario does the same work on every run.

use std::collections::BTreeMap;

use acacia_app::App;
use acacia_editor_host::render_coordinator::tick::ProfilerPanelUpdate;
use acacia_editor_host::viewport_input::DragMode;
use acacia_profiler::{
    FrameDetail, FrameSummary, PhaseTimings, ProfilerSnapshot, SpanRecord, SystemTiming,
};
use acacia_ui::UiElementId;
use acacia_window::{
    PRIMARY_WINDOW_ID, WindowEvent, WindowEventKind, WindowInputFrames, WindowTextEvent,
    WindowWheel, WindowWheelPhase, WindowWheelUnit,
};

use crate::measure::Frame;
use crate::rig::Rig;
use crate::support;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    /// Nothing happens.
    Idle,
    /// The Profiler panel shows a live capture that changes every frame.
    Profiler,
    /// Alt and a left drag orbit the scene view's camera.
    Orbit,
    /// The Inspector scrolls down and back, comes to rest, and then a field
    /// is clicked, typed into and committed.
    Inspector,
    /// The Hierarchy scrolls down and back under a moving pointer.
    Hierarchy,
}

impl Scenario {
    pub const ALL: [Scenario; 5] = [
        Scenario::Idle,
        Scenario::Profiler,
        Scenario::Orbit,
        Scenario::Inspector,
        Scenario::Hierarchy,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Scenario::Idle => "idle",
            Scenario::Profiler => "profiler",
            Scenario::Orbit => "orbit",
            Scenario::Inspector => "inspector",
            Scenario::Hierarchy => "hierarchy",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|scenario| scenario.name() == name)
    }
}

/// The fewest frames every scenario's script fits in.
pub const MIN_FRAMES: usize = 30;

/// What a scenario's frames cost and the UI work they did.
pub struct Measured {
    pub frames: Vec<Frame>,
    pub counters: BTreeMap<String, u64>,
}

/// Run `scenario` for `frames` frames on `rig`, calling `each_frame` before
/// each frame's update, and measure them.
pub fn measure(
    rig: &mut Rig,
    scenario: Scenario,
    frames: usize,
    each_frame: &mut dyn FnMut(&mut App),
) -> Measured {
    run(rig, scenario, frames, each_frame, true)
}

/// Run the same input and correctness assertions without schedule timings.
pub fn exercise(
    rig: &mut Rig,
    scenario: Scenario,
    frames: usize,
    each_frame: &mut dyn FnMut(&mut App),
) -> Measured {
    run(rig, scenario, frames, each_frame, false)
}

fn run(
    rig: &mut Rig,
    scenario: Scenario,
    frames: usize,
    each_frame: &mut dyn FnMut(&mut App),
    timing: bool,
) -> Measured {
    assert!(frames >= MIN_FRAMES, "a scenario needs {MIN_FRAMES} frames");
    acacia_ecs::enable_profiling(false);
    let script = Script::prepare(rig, scenario, frames);
    // What setting up did is not the scenario's.
    let _ = acacia_ui::test_support::take_counters();
    let profiling = timing.then(|| {
        let _ = acacia_ecs::take_frame_timings();
        acacia_ecs::enable_profiling(true);
        Profiling
    });
    let mut measured = Measured {
        frames: Vec::with_capacity(frames),
        counters: BTreeMap::new(),
    };
    for index in 0..frames {
        script.input(rig, index);
        each_frame(&mut rig.app);
        support::host_frame(&mut rig.app);
        let frame = if timing {
            let timings = acacia_ecs::take_frame_timings().expect("a profiled frame is timed");
            Frame::from_timings(&timings)
        } else {
            Frame {
                total_us: 0.0,
                phases: Default::default(),
            }
        };
        measured.frames.push(frame);
        for (name, count) in acacia_ui::test_support::take_counters() {
            *measured.counters.entry(name.to_owned()).or_default() += count;
        }
        rig.thread.handle().with_session(|_| ());
        script.check(rig, index);
    }
    drop(profiling);
    script.finish(rig);
    measured
}

struct Profiling;

impl Drop for Profiling {
    fn drop(&mut self) {
        acacia_ecs::enable_profiling(false);
    }
}

/// What a scenario found in the shell to aim its input at.
enum Script {
    Idle,
    Profiler,
    Orbit {
        center: [f32; 2],
        frames: usize,
    },
    Inspector {
        over: [f32; 2],
        /// The key of the row that edits the selected node's position, and
        /// where its first channel's field is.
        field: (String, [f32; 2]),
        frames: usize,
    },
    Hierarchy {
        over: [f32; 2],
        frames: usize,
    },
}

/// Frames of the Inspector's edit: press, release, select all, three
/// typed characters, and Return down and up.
const EDIT_FRAMES: usize = 9;

/// Frames a wheel scroll's glide takes to come to rest, which takes 0.18 s
/// at one 1/60 s refresh a frame, before the Inspector's edit aims at a
/// field.
const REST_FRAMES: usize = 12;

/// Frames after the edit, for its commit to come back from the session.
const COMMIT_FRAMES: usize = 4;

/// The radius in pixels of the orbit drag's circle, and the frames one
/// turn takes.
const ORBIT_RADIUS: f32 = 80.0;
const ORBIT_TURN: f32 = 60.0;

/// Wheel lines per frame of a scroll.
const SCROLL_LINES: f32 = 3.0;

impl Script {
    fn prepare(rig: &mut Rig, scenario: Scenario, frames: usize) -> Self {
        match scenario {
            Scenario::Idle => Script::Idle,
            Scenario::Profiler => {
                show(rig, "profiler");
                Script::Profiler
            }
            Scenario::Orbit => Script::Orbit {
                center: rig.point("world-input"),
                frames,
            },
            Scenario::Inspector => {
                assert!(
                    frames >= 2 + REST_FRAMES + EDIT_FRAMES + COMMIT_FRAMES,
                    "the edit fits after the scroll"
                );
                Script::Inspector {
                    over: rig.point("inspector-fields"),
                    field: {
                        let (key, element) = position_field(rig)
                            .expect("the Inspector shows the selected node's position");
                        (key, rig.center(element))
                    },
                    frames,
                }
            }
            Scenario::Hierarchy => Script::Hierarchy {
                over: rig.point("hierarchy"),
                frames,
            },
        }
    }

    fn input(&self, rig: &mut Rig, index: usize) {
        let app = &mut rig.app;
        match self {
            Script::Idle => {}
            Script::Profiler => app
                .world
                .resource_mut::<acacia_editor_ui::profiler::EditorProfiler>()
                .receive(profiler_update(index)),
            Script::Orbit { center, frames } => {
                let last = index + 1 == *frames;
                if index == 0 {
                    keys(app, &[("AltLeft", true)]);
                }
                let turn = (index.saturating_sub(1)) as f32 * std::f32::consts::TAU / ORBIT_TURN;
                let at = [
                    center[0] + ORBIT_RADIUS * turn.cos() - ORBIT_RADIUS,
                    center[1] + ORBIT_RADIUS * turn.sin(),
                ];
                let held: &[&str] = if index == 0 || last {
                    &[]
                } else {
                    &["LeftButton"]
                };
                pointer(app, at, held);
                if last {
                    keys(app, &[("AltLeft", false)]);
                }
            }
            Script::Inspector {
                over,
                field,
                frames,
            } => {
                let scroll = (frames - REST_FRAMES - EDIT_FRAMES - COMMIT_FRAMES) / 2;
                if index < 2 * scroll {
                    let lines = if index < scroll {
                        -SCROLL_LINES
                    } else {
                        SCROLL_LINES
                    };
                    wheel(app, *over, lines);
                } else if index >= 2 * scroll + REST_FRAMES {
                    edit(app, field.1, index - 2 * scroll - REST_FRAMES);
                }
            }
            Script::Hierarchy { over, frames } => {
                let jitter = [(index % 7) as f32 - 3.0, (index % 5) as f32 - 2.0];
                let lines = if index < frames / 2 {
                    -SCROLL_LINES
                } else {
                    SCROLL_LINES
                };
                wheel(app, [over[0] + jitter[0], over[1] + jitter[1]], lines);
            }
        }
    }

    /// Check that the input reached what it aims at.
    fn check(&self, rig: &Rig, index: usize) {
        if let (Script::Orbit { .. }, 2) = (self, index) {
            let mode = rig
                .thread
                .handle()
                .with_services(|services| services.viewport_input().borrow().drag_mode());
            assert_eq!(
                mode,
                Some(Some(DragMode::Orbit)),
                "Alt and a left drag orbit"
            );
        }
    }

    fn finish(&self, rig: &Rig) {
        if let Script::Inspector {
            field: (key, _), ..
        } = self
        {
            let value = inspector_row(rig, key).map(|row| row.value_x);
            assert_eq!(value.as_deref(), Some("2.500"), "the typed value committed");
        }
    }
}

/// Step `step` of clicking the field at `at`, selecting what it holds, and
/// typing `2.5` over it with Return; nothing after the edit.
fn edit(app: &mut App, at: [f32; 2], step: usize) {
    match step {
        0 => pointer(app, at, &["LeftButton"]),
        1 => pointer(app, at, &[]),
        2 => keys(app, &[("End", true), ("End", false)]),
        3 => keys(
            app,
            &[
                ("ShiftLeft", true),
                ("Home", true),
                ("Home", false),
                ("ShiftLeft", false),
            ],
        ),
        4..=6 => {
            let typed = ["2", ".", "5"][step - 4];
            app.world
                .resource_mut::<WindowInputFrames>()
                .ingest(&WindowEvent {
                    id: PRIMARY_WINDOW_ID,
                    kind: WindowEventKind::Text(WindowTextEvent::Committed(typed.into())),
                });
        }
        7 => keys(app, &[("Enter", true)]),
        8 => keys(app, &[("Enter", false)]),
        _ => {}
    }
}

fn pointer(app: &mut App, at: [f32; 2], held: &[&str]) {
    app.world
        .resource_mut::<WindowInputFrames>()
        .drive_pointer(PRIMARY_WINDOW_ID, at, held);
}

fn wheel(app: &mut App, at: [f32; 2], lines: f32) {
    let frames = app.world.resource_mut::<WindowInputFrames>();
    frames.drive_pointer(PRIMARY_WINDOW_ID, at, &[]);
    frames.drive_wheel(
        PRIMARY_WINDOW_ID,
        WindowWheel {
            unit: WindowWheelUnit::Lines,
            phase: WindowWheelPhase::Moved,
            delta: [0.0, lines],
        },
    );
}

fn keys(app: &mut App, edges: &[(&str, bool)]) {
    let frames = app.world.resource_mut::<WindowInputFrames>();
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

/// Select the tab of `panel` as clicking it does: the session's dock
/// selects it, and the shell's dock frame, which the driver carries over
/// the way the app does, shows it in the leaf that holds its tab.
fn show(rig: &mut Rig, panel: &str) {
    use acacia_editor_ui::dock::EditorDock;
    let owned = panel.to_owned();
    let selected = rig
        .thread
        .handle()
        .with_services(move |services| services.dock().borrow_mut().open_or_select_panel(&owned))
        .expect("the session thread runs");
    assert!(selected, "the session's dock selects `{panel}`");
    let leaf = rig
        .app
        .world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&PRIMARY_WINDOW_ID.0)
        .expect("the main window has a dock frame")
        .leaves
        .iter_mut()
        .find(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == panel))
        .unwrap_or_else(|| panic!("a dock leaf holds the `{panel}` tab"));
    for tab in &mut leaf.tabs {
        tab.active = tab.panel_id == panel;
    }
    leaf.selected_panel = panel.to_owned();
    leaf.selected_panel_known = true;
    support::run_until_idle(&mut rig.app);
    let element = rig
        .element(&format!("{panel}-panel"))
        .unwrap_or_else(|| panic!("the shell has a `{panel}` panel"));
    let shown = {
        let store = rig.app.world.resource::<acacia_ui::UiDocumentStore>();
        let document = store.get(rig.canvas).expect("the shell is mounted");
        acacia_ui::presentation_element_rect(&rig.app.world, document, element)
            .is_ok_and(|rect| rect.width.get() > 0.0 && rect.height.get() > 0.0)
    };
    assert!(shown, "the dock shows `{panel}`");
}

/// The Inspector row that edits the selected node's position, and its
/// first channel's field.
fn position_field(rig: &Rig) -> Option<(String, UiElementId)> {
    let row = inspector_row_by_field(rig, "position")?;
    let store = rig.app.world.resource::<acacia_ui::UiDocumentStore>();
    let document = store.get(rig.canvas)?;
    let view = document.element_handle("inspector-fields")?;
    let field = document.collection_item_handle(
        view,
        &acacia_ui::UiSelectionKey::Text(row.key.clone()),
        "field-channel-0",
    )?;
    Some((row.key, field))
}

fn inspector_rows(rig: &Rig) -> Vec<acacia_editor::presentation::inspector::InspectorRow> {
    let snapshot = rig.thread.handle().read();
    let structure =
        acacia_editor::presentation::asset_structure::AssetStructurePanel::from_snapshot(
            &snapshot.snapshot,
        );
    acacia_editor::presentation::inspector::InspectorPanel::from_snapshot(
        &snapshot.snapshot,
        &structure,
    )
    .rows
}

fn inspector_row_by_field(
    rig: &Rig,
    field_key: &str,
) -> Option<acacia_editor::presentation::inspector::InspectorRow> {
    inspector_rows(rig)
        .into_iter()
        .find(|row| row.field_key == field_key)
}

fn inspector_row(
    rig: &Rig,
    key: &str,
) -> Option<acacia_editor::presentation::inspector::InspectorRow> {
    inspector_rows(rig).into_iter().find(|row| row.key == key)
}

/// The phases a profiled frame's systems run in.
const PHASES: [&str; 7] = [
    "EarlyUpdate",
    "FixedUpdate",
    "Update",
    "LateUpdate",
    "PreRender",
    "Render",
    "PostRender",
];

/// A live capture as the profiler sends it after frame `index`: the last
/// 120 frames, and the newest one's systems and spans, all of it changing.
fn profiler_update(index: usize) -> ProfilerPanelUpdate {
    let newest = 1_000 + index as u64;
    let cost = |frame: u64| 8_000.0 + (frame * 37 % 4_000) as f64;
    let summaries = (newest - 119..=newest)
        .map(|frame_number| FrameSummary {
            frame_number,
            total_us: cost(frame_number),
        })
        .collect();
    let systems = (0..24u64)
        .map(|system| SystemTiming {
            name: format!("system_{system:02}"),
            phase: PHASES[system as usize % PHASES.len()].into(),
            duration_us: ((newest + system) * 13 % 500) as f64,
            thread_index: 0,
        })
        .collect();
    let spans = (0..16u64)
        .map(|span| SpanRecord {
            name: format!("span_{span:02}"),
            start_us: span as f64 * 100.0,
            duration_us: 50.0 + ((newest + span) % 50) as f64,
            depth: (span % 4) as u32,
            thread_id: 0,
        })
        .collect();
    ProfilerPanelUpdate {
        enabled: true,
        follow_live: true,
        snapshot: ProfilerSnapshot {
            summaries,
            selected_detail: Some(FrameDetail {
                frame_number: newest,
                total_us: cost(newest),
                phases: PhaseTimings::default(),
                systems,
                spans,
                gpu_passes: Vec::new(),
            }),
        },
    }
}
