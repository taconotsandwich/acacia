//! The Behavior Inspector window: what the brains of the running Play session are doing, and the
//! conditions it can answer for them. It draws what `model` reads, on lines its document already
//! holds, so a brain with more than fits says how many more it has.

use std::time::Duration;

use acacia_editor_rs::{
    EditorContext, EditorGui, EditorWindow, EditorWindows, Value, WindowHandle, editor_window,
};

pub mod model;

use crate::inspector_lines::{on_click, paint, section};
use model::{BehaviorInspection, InspectorRow};

acacia_editor_rs::package_asset!("behavior-inspector.html");

const DOCUMENT: &str = "package://acacia-graph/behavior-inspector.html";
const REFRESH: Duration = Duration::from_millis(250);
/// As many lines of each kind as the document holds.
const CONDITION_LINES: usize = 12;
const ROW_LINES: usize = 32;
const HISTORY_LINES: usize = 32;

#[derive(Default)]
pub struct BehaviorInspector {
    inspection: BehaviorInspection,
    gui: Option<EditorGui<Self>>,
    /// The text every element shows, so an unchanged answer draws nothing.
    painted: Vec<(String, String)>,
}

impl BehaviorInspector {
    fn with_routes(
        &mut self,
        act: impl FnOnce(
            &mut BehaviorInspection,
            &dyn Fn(&str, Value) -> Result<Value, String>,
        ) -> Result<(), String>,
    ) -> Result<(), String> {
        let context = EditorContext::current()?;
        let routes = |route: &str, arguments: Value| context.invoke(route, arguments);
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
            "condition",
            CONDITION_LINES,
            inspection.conditions(),
        );
        section(&mut lines, "row", ROW_LINES, inspection.rows());
        section(&mut lines, "history", HISTORY_LINES, inspection.history());
        lines
    }
}

#[editor_window(
    id = "acacia.behavior.inspector",
    title = "Behavior Inspector",
    dock = "Right"
)]
impl EditorWindow for BehaviorInspector {
    fn on_enable(&mut self, window: &WindowHandle) -> Result<(), String> {
        window.properties_mut()?.set_update_interval(REFRESH)?;
        Ok(())
    }

    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        gui.load(DOCUMENT)?;
        for index in 0..CONDITION_LINES {
            on_click(gui, format!("condition-{index}"), move |window| {
                window.with_routes(|inspection, routes| inspection.toggle_condition(index, routes))
            })?;
        }
        for index in 0..ROW_LINES {
            on_click(gui, format!("row-{index}"), move |window| {
                window
                    .with_routes(|inspection, routes| select(inspection, routes, Line::Row(index)))
            })?;
        }
        for index in 0..HISTORY_LINES {
            on_click(gui, format!("history-{index}"), move |window| {
                window.with_routes(|inspection, routes| {
                    select(inspection, routes, Line::History(index))
                })
            })?;
        }
        self.gui = Some(gui.clone());
        self.painted.clear();
        Ok(())
    }

    fn on_update(&mut self, _: &WindowHandle) -> Result<(), String> {
        self.with_routes(|inspection, routes| inspection.refresh(routes))
    }
}

enum Line {
    Row(usize),
    History(usize),
}

fn select(
    inspection: &mut BehaviorInspection,
    routes: &dyn Fn(&str, Value) -> Result<Value, String>,
    line: Line,
) -> Result<(), String> {
    let row: Option<InspectorRow> = match line {
        Line::Row(index) => inspection.rows().get(index).cloned(),
        Line::History(index) => inspection.history().get(index).cloned(),
    };
    if let Some(row) = row {
        inspection.select(&row, routes)?;
    }
    Ok(())
}

#[acacia_script_rs::editor::menu_item("Window/Behavior Inspector")]
fn open_behavior_inspector() {
    if let Err(error) = EditorWindows::open::<BehaviorInspector>() {
        eprintln!("The Behavior Inspector did not open: {error}");
    }
}

#[cfg(test)]
#[path = "../tests/behavior_inspector.rs"]
mod tests;
