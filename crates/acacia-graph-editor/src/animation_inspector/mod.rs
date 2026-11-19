//! The Animation Inspector window: what the running Play session or an animation preview is playing,
//! blending and evaluating, and what it did. It draws what `model` reads, on lines its document
//! already holds, so a session with more than fits says how many more it has.

use std::time::Duration;

use acacia_editor_rs::{
    EditorContext, EditorGui, EditorWindow, EditorWindows, WindowHandle, editor_window,
};

pub mod model;

use crate::inspector_lines::{InspectorRoutes, on_click, paint, section};
use model::{AnimationInspection, AnimationRow};

acacia_editor_rs::package_asset!("animation-inspector.html");

const DOCUMENT: &str = "package://acacia-graph/animation-inspector.html";
const REFRESH: Duration = Duration::from_millis(250);
/// As many lines of each kind as the document holds.
const STATE_LINES: usize = 8;
const PLAYBACK_LINES: usize = 16;
const BLENDING_LINES: usize = 16;
const POSE_LINES: usize = 24;
const HISTORY_LINES: usize = 32;
/// What the step buttons move a preview's clock by. A preview has no other clock.
const FRAME: f32 = 1.0 / 30.0;
const SECOND: f32 = 1.0;

#[derive(Default)]
pub struct AnimationInspector {
    inspection: AnimationInspection,
    gui: Option<EditorGui<Self>>,
    /// The text every element shows, so an unchanged answer draws nothing.
    painted: Vec<(String, String)>,
}

impl AnimationInspector {
    fn with_routes(
        &mut self,
        act: impl FnOnce(&mut AnimationInspection, InspectorRoutes<'_>) -> Result<(), String>,
    ) -> Result<(), String> {
        let context = EditorContext::current()?;
        let routes = |route: &str, arguments| context.invoke(route, arguments);
        if let Err(error) = act(&mut self.inspection, &routes) {
            self.inspection.report(error);
        }
        match &self.gui {
            Some(gui) => paint(gui, self.lines(), &mut self.painted),
            None => Ok(()),
        }
    }

    fn lines(&self) -> Vec<(String, String)> {
        let inspection = &self.inspection;
        let mut lines = vec![
            ("status".to_owned(), inspection.status().to_owned()),
            ("notice".to_owned(), inspection.notice().to_owned()),
        ];
        section(
            &mut lines,
            "state",
            STATE_LINES,
            inspection.preview_states(),
        );
        section(
            &mut lines,
            "playback",
            PLAYBACK_LINES,
            inspection.playback(),
        );
        section(
            &mut lines,
            "blending",
            BLENDING_LINES,
            inspection.blending(),
        );
        section(&mut lines, "pose", POSE_LINES, inspection.pose_graph());
        section(&mut lines, "history", HISTORY_LINES, inspection.history());
        lines
    }
}

fn select(
    inspection: &mut AnimationInspection,
    routes: InspectorRoutes<'_>,
    row: Option<AnimationRow>,
) -> Result<(), String> {
    if let Some(row) = row {
        inspection.select(&row, routes)?;
    }
    Ok(())
}

fn on_rows(
    gui: &EditorGui<AnimationInspector>,
    prefix: &str,
    count: usize,
    rows: fn(&AnimationInspection) -> &[AnimationRow],
) -> Result<(), String> {
    for index in 0..count {
        on_click(gui, format!("{prefix}-{index}"), move |window| {
            window.with_routes(|inspection, routes| {
                let row = rows(inspection).get(index).cloned();
                select(inspection, routes, row)
            })
        })?;
    }
    Ok(())
}

#[editor_window(
    id = "acacia.animation.inspector",
    title = "Animation Inspector",
    dock = "Right"
)]
impl EditorWindow for AnimationInspector {
    fn on_enable(&mut self, window: &WindowHandle) -> Result<(), String> {
        window.properties_mut()?.set_update_interval(REFRESH)?;
        Ok(())
    }

    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        gui.load(DOCUMENT)?;
        on_click(gui, "preview-open".to_owned(), |window| {
            window.with_routes(AnimationInspection::open_preview)
        })?;
        on_click(gui, "preview-frame".to_owned(), |window| {
            window.with_routes(|inspection, routes| inspection.step_preview(FRAME, routes))
        })?;
        on_click(gui, "preview-second".to_owned(), |window| {
            window.with_routes(|inspection, routes| inspection.step_preview(SECOND, routes))
        })?;
        on_click(gui, "preview-interrupt".to_owned(), |window| {
            window.with_routes(AnimationInspection::interrupt_preview)
        })?;
        on_click(gui, "preview-close".to_owned(), |window| {
            window.with_routes(AnimationInspection::close_preview)
        })?;
        for index in 0..STATE_LINES {
            on_click(gui, format!("state-{index}"), move |window| {
                window
                    .with_routes(|inspection, routes| inspection.play_preview_state(index, routes))
            })?;
        }
        on_rows(
            gui,
            "playback",
            PLAYBACK_LINES,
            AnimationInspection::playback,
        )?;
        on_rows(
            gui,
            "blending",
            BLENDING_LINES,
            AnimationInspection::blending,
        )?;
        on_rows(gui, "pose", POSE_LINES, AnimationInspection::pose_graph)?;
        on_rows(gui, "history", HISTORY_LINES, AnimationInspection::history)?;
        self.gui = Some(gui.clone());
        self.painted.clear();
        Ok(())
    }

    fn on_update(&mut self, _: &WindowHandle) -> Result<(), String> {
        self.with_routes(AnimationInspection::refresh)
    }
}

#[acacia_script_rs::editor::menu_item("Window/Animation Inspector")]
fn open_animation_inspector() {
    if let Err(error) = EditorWindows::open::<AnimationInspector>() {
        eprintln!("The Animation Inspector did not open: {error}");
    }
}

#[cfg(test)]
#[path = "../tests/animation_inspector.rs"]
mod tests;
