use acacia_editor_rs::{
    EditorGui, FieldDrawer, FieldHandle, PropertyValue, field_drawer,
    ui::{UIEventId, UIEventPhase},
};
#[derive(Default)]
struct Range;
#[field_drawer(drawer_attributes::RangeSlider)]
impl FieldDrawer for Range {
    fn create_field_gui(
        &mut self,
        gui: &EditorGui<Self>,
        field: &FieldHandle,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if field.component() != "script://Rust/drawer_game::Turret"
            || field.path() != "arc"
            || field.display_name() != "Arc"
            || field.argument::<String>("label")? != "Arc"
            || field.has_argument("snap")
        {
            return Err("Incorrect Rust field or arguments".into());
        }
        let max = field.argument::<f64>("max")?;
        if field.get_value()? != PropertyValue::float(0.0) {
            return Err("Incorrect Rust field value".into());
        }
        let field = field.clone();
        gui.load("assets/editor/Turret.html")?;
        gui.on_action("turret-fire", move |_, gui, action| {
            if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
                assert!(field.set_value(PropertyValue::Array { items: vec![] }).is_err());
                field.set_value(PropertyValue::float(max))?;
                if field.get_value()? != PropertyValue::float(max) {
                    return Err("Rust field did not change".into());
                }
                let p = gui.presentation()?.ok_or("The editor UI canvas is not mounted")?;
                if let Some(status) = p.find_element("turret-status")? {
                    p.set_text(status, "fired")?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}
#[derive(Default)]
struct Later;
#[field_drawer(drawer_attributes::Alternate)]
impl FieldDrawer for Later {
    fn create_field_gui(
        &mut self,
        _: &EditorGui<Self>,
        _: &FieldHandle,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Err("A later attribute must not win".into())
    }
}
