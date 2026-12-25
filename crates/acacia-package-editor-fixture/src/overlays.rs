//! The viewport overlays of the editor app's overlay tests, shown while the
//! `overlays` part is on: `fixture.stats` while a node is selected, its
//! panel the project's `Stats.html` with an Apply button, and
//! `fixture.broken`, whose panel content fails.

use acacia_editor_rs::{EditorContext, EditorGui, EditorOverlay, json, overlay};

use crate::record::part;

#[derive(Default)]
struct Stats;

#[overlay(id = "fixture.stats", title = "Stats", default_display = true)]
impl EditorOverlay for Stats {
    fn visible(&self) -> bool {
        part("overlays")
            && EditorContext::current()
                .and_then(|context| context.invoke("Acacia.Editor.Session.Selection.Nodes", json!({})))
                .ok()
                .and_then(|value| value.as_array().map(|nodes| !nodes.is_empty()))
                .unwrap_or(false)
    }

    fn create_panel_content(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.load("assets/editor/Stats.html")?;
        gui.on_action("stats-apply", |_, gui, action| {
            if action.event_type() == "click" {
                let doc = gui.document()?.ok_or("The editor UI canvas is not mounted")?;
                if let Some(status) = doc.get_element_by_id("stats-status")? {
                    status.set_text_content("applied")?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}

#[derive(Default)]
struct Broken;

#[overlay(id = "fixture.broken", title = "Broken", default_display = true)]
impl EditorOverlay for Broken {
    fn visible(&self) -> bool {
        part("overlays")
    }

    fn create_panel_content(&mut self, _: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Err("fixture overlay GUI failed".into())
    }
}
