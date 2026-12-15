use acacia_editor_rs::{
    EditorGui, FieldDrawer, FieldHandle, PropertyValue, custom_field_drawer,
    ui::{UIEventId, UIEventPhase},
};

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
            if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
                field.set_value(PropertyValue::int(min.into()))?;
                if field.get_value()? != PropertyValue::int(min.into()) {
                    return Err("The drawer field value did not change".into());
                }
                let presentation = gui.presentation()?.ok_or("The editor UI canvas is not mounted")?;
                if let Some(status) = presentation.find_element("turret-status")? {
                    presentation.set_text(status, "fired")?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}
