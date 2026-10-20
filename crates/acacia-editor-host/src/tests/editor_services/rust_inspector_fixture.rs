use acacia_editor_rs::{component_editor, ComponentEditor, InspectorTarget, ValidationResult, FrameBounds};

#[derive(Default)]
struct TurretEditor;
#[component_editor("script://GameAssembly/Game.Turret")]
impl ComponentEditor for TurretEditor {
    fn on_added(&self, target: &mut InspectorTarget) -> Result<(), String> { target.set("Count",5) }
    fn validate(&self, target: &InspectorTarget, _: &str) -> Result<ValidationResult, String> {
        let count: i64 = target.get("Count")?;
        Ok(if count < 0 { ValidationResult::refuse("negative count", None) }
           else if count > 10 { ValidationResult::refuse("capped count", Some(Box::new(|target| target.set("Count", 10)))) }
           else { ValidationResult::Ok })
    }
    fn on_changed(&self, target: &mut InspectorTarget, _: &str) -> Result<(), String> { target.set("Doubled",target.get::<i64>("Count")?*2) }
    fn has_frame_bounds(&self) -> bool { true }
    fn get_frame_bounds(&self, target: &InspectorTarget) -> Result<FrameBounds, String> { Ok(FrameBounds { center: [0.0,target.get("Count")?,0.0], extents: [1.0;3] }) }
}
