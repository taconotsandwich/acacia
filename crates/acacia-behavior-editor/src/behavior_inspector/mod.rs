//! The Behavior Inspector window: what the brains of the running Play session are doing, and the
//! conditions it can answer for them. It draws what `model` reads, on lines its document already
//! holds, so a brain with more than fits says how many more it has.

use std::time::Duration;

use acacia_editor_rs::{EditorGui, EditorWindow, EditorWindows, WindowHandle, editor_window};

pub mod model;

use acacia_graph_editor::inspector_lines::{
    InspectorModel, InspectorRoutes, InspectorWindowCore, header_lines, on_click, section,
};
use model::{BehaviorInspection, BehaviorInspectorError, InspectorRow};

acacia_editor_rs::package_asset!("behavior-inspector.html");

const DOCUMENT: &str = "package://acacia-behavior/behavior-inspector.html";
const REFRESH: Duration = Duration::from_millis(250);
/// As many lines of each kind as the document holds.
const CONDITION_LINES: usize = 12;
const ROW_LINES: usize = 32;
const HISTORY_LINES: usize = 32;

impl InspectorModel for BehaviorInspection {
    fn report_error(&mut self, error: String) {
        self.report(error);
    }
}

#[derive(Default)]
pub struct BehaviorInspector {
    core: InspectorWindowCore<Self, BehaviorInspection>,
}

impl BehaviorInspector {
    fn with_routes(
        &mut self,
        act: impl FnOnce(&mut BehaviorInspection, InspectorRoutes<'_>) -> Result<(), BehaviorInspectorError>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.core.with_routes(act, Self::lines)
    }

    fn lines(inspection: &BehaviorInspection) -> Vec<(String, String)> {
        let mut lines = header_lines(inspection.status(), inspection.notice());
        section(&mut lines, "condition", CONDITION_LINES, inspection.conditions());
        section(&mut lines, "row", ROW_LINES, inspection.rows());
        section(&mut lines, "history", HISTORY_LINES, inspection.history());
        lines
    }
}

#[editor_window(id = "acacia.behavior.inspector", title = "Behavior Inspector", dock = "Right")]
impl EditorWindow for BehaviorInspector {
    fn on_enable(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        InspectorWindowCore::<Self, BehaviorInspection>::on_enable(window, REFRESH)
    }

    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.load(DOCUMENT)?;
        for index in 0..CONDITION_LINES {
            on_click(gui, format!("condition-{index}"), move |window| {
                window.with_routes(|inspection, routes| inspection.toggle_condition(index, routes))
            })?;
        }
        for index in 0..ROW_LINES {
            on_click(gui, format!("row-{index}"), move |window| {
                window.with_routes(|inspection, routes| select(inspection, routes, Line::Row(index)))
            })?;
        }
        for index in 0..HISTORY_LINES {
            on_click(gui, format!("history-{index}"), move |window| {
                window.with_routes(|inspection, routes| select(inspection, routes, Line::History(index)))
            })?;
        }
        self.core.set_gui(gui);
        Ok(())
    }

    fn on_update(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.with_routes(|inspection, routes| inspection.refresh(routes))
    }
}

enum Line {
    Row(usize),
    History(usize),
}

fn select(
    inspection: &mut BehaviorInspection,
    routes: InspectorRoutes<'_>,
    line: Line,
) -> Result<(), BehaviorInspectorError> {
    let row: Option<InspectorRow> = match line {
        Line::Row(index) => inspection.rows().get(index).cloned(),
        Line::History(index) => inspection.history().get(index).cloned(),
    };
    if let Some(row) = row {
        inspection.select(&row, routes)?;
    }
    Ok(())
}

#[acacia_script_rs::script::editor::menu_item("Window/Behavior Inspector")]
fn open_behavior_inspector() {
    if let Err(error) = EditorWindows::open::<BehaviorInspector>() {
        eprintln!("The Behavior Inspector did not open: {error}");
    }
}

#[cfg(test)]
#[path = "../tests/behavior_inspector.rs"]
mod tests;
