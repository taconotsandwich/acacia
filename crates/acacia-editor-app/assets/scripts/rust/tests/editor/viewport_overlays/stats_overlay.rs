use acacia_editor_rs::{overlay, EditorOverlay, EditorGui, EditorContext, json, ui::{UIEventId, UIEventPhase}};
#[derive(Default)]
struct Stats;
#[overlay(id = "fixture.stats", title = "Stats", default_display = true)]
impl EditorOverlay for Stats {
    fn visible(&self) -> bool {
        EditorContext::current().and_then(|context| context.invoke("Acacia.Editor.World.Selection.Nodes", json!({})))
            .ok().and_then(|value| value.as_array().map(|nodes| !nodes.is_empty())).unwrap_or(false)
    }
    fn create_panel_content(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.load("assets/editor/Stats.html")?;
        gui.on_action("stats-apply", |_, gui, action| {
            if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
                let presentation = gui.presentation()?.ok_or("The editor UI canvas is not mounted")?;
                if let Some(status) = presentation.find_element("stats-status")? {
                    presentation.set_text(status, "applied")?;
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
    fn create_panel_content(&mut self, _: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Err("fixture overlay GUI failed".into())
    }
}
