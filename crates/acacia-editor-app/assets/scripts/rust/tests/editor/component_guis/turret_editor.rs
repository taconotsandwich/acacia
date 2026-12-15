use acacia_editor_rs::{component_editor, ComponentEditor, InspectorGui, InspectorTarget, EditorContext, json, ui::{UIEventId, UIEventPhase}};
use std::cell::Cell;
#[derive(Default)]
struct TurretEditor { changes: Cell<u32> }
#[component_editor("script://GameAssembly/Game.Turret")]
impl ComponentEditor for TurretEditor {
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.load("assets/editor/Turret.html")?;
        gui.on_action("turret-fire", |editor, gui, action| {
            if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
                EditorContext::current()?.invoke("Acacia.Editor.Inspection.Inspector.SetValue", json!({
                    "node": gui.node(), "componentType": "script://GameAssembly/Game.Turret", "path": "Count", "value": 1
                }))?;
                if editor.changes.get() != 1 { return Err("OnChanged did not run on this GUI's cached editor".into()); }
                let presentation = gui.presentation()?.ok_or("The editor UI canvas is not mounted")?;
                if let Some(status) = presentation.find_element("turret-status")? { presentation.set_text(status, "fired")?; }
            }
            Ok(())
        })?;
        Ok(())
    }
    fn on_changed(&self, _: &mut InspectorTarget, _: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> { self.changes.set(self.changes.get() + 1); Ok(()) }
}
