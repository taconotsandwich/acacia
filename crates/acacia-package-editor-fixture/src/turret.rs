//! The inspector GUIs of the editor app's component GUI tests: a component
//! editor for the `Game.Turret` script and a field drawer for fields that
//! carry `Game.RangeSliderAttribute`. Both load the project's `Turret.html`
//! and answer its Fire button.

use std::cell::Cell;

use acacia_editor_rs::{
    ComponentEditor, EditorContext, EditorGui, FieldDrawer, FieldHandle, InspectorGui, InspectorTarget, PropertyValue,
    component_editor, custom_field_drawer, json,
};

#[derive(Default)]
struct TurretEditor {
    changes: Cell<u32>,
}

#[component_editor("script://GameAssembly/Game.Turret")]
impl ComponentEditor for TurretEditor {
    fn create_inspector_gui(&self, gui: &InspectorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.load("assets/editor/Turret.html")?;
        gui.on_action("turret-fire", |editor, gui, action| {
            if action.event_type() == "click" {
                EditorContext::current()?.invoke(
                    "Acacia.Editor.Session.Inspector.SetValue",
                    json!({
                        "node": gui.node(),
                        "componentType": "script://GameAssembly/Game.Turret",
                        "path": "Count",
                        "value": 1
                    }),
                )?;
                if editor.changes.get() != 1 {
                    return Err("OnChanged did not run on this GUI's cached editor".into());
                }
                let doc = gui.document()?.ok_or("The editor UI canvas is not mounted")?;
                if let Some(status) = doc.get_element_by_id("turret-status")? {
                    status.set_text_content("fired")?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    fn on_changed(&self, _: &mut InspectorTarget, _: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.changes.set(self.changes.get() + 1);
        Ok(())
    }
}

#[derive(Default)]
struct RangeSlider;

#[custom_field_drawer("script://GameAssembly/Game.RangeSliderAttribute")]
impl FieldDrawer for RangeSlider {
    fn create_field_gui(
        &mut self,
        gui: &EditorGui<Self>,
        field: &FieldHandle,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if field.path() != "Count" || !field.has_argument("min") || field.get_value()? != PropertyValue::int(0) {
            return Err("The drawer did not receive its field and arguments".into());
        }
        let min = field.argument::<i32>("min")?;
        let field = field.clone();
        gui.load("assets/editor/Turret.html")?;
        gui.on_action("turret-fire", move |_, gui, action| {
            if action.event_type() == "click" {
                field.set_value(PropertyValue::int(min.into()))?;
                if field.get_value()? != PropertyValue::int(min.into()) {
                    return Err("The drawer field value did not change".into());
                }
                let doc = gui.document()?.ok_or("The editor UI canvas is not mounted")?;
                if let Some(status) = doc.get_element_by_id("turret-status")? {
                    status.set_text_content("fired")?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}
