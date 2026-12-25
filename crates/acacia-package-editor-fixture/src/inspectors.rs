//! The component editor of the host's inspector test, for the
//! `Game.Sentry` script: it seeds, validates, derives and frames the
//! script's fields.

use acacia_editor_rs::{Aabb3D, ComponentEditor, InspectorTarget, ValidationResult, component_editor};

#[derive(Default)]
struct SentryEditor;

#[component_editor("script://GameAssembly/Game.Sentry")]
impl ComponentEditor for SentryEditor {
    fn on_added(&self, target: &mut InspectorTarget) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        target.set("Count", 5)?;
        Ok(())
    }

    fn validate(
        &self,
        target: &InspectorTarget,
        _: &str,
    ) -> Result<ValidationResult, Box<dyn std::error::Error + Send + Sync>> {
        let count: i64 = target.get("Count")?;
        Ok(if count < 0 {
            ValidationResult::refuse("negative count", None)
        } else if count > 10 {
            ValidationResult::refuse(
                "capped count",
                Some(Box::new(|target| {
                    target.set("Count", 10)?;
                    Ok(())
                })),
            )
        } else {
            ValidationResult::Ok
        })
    }

    fn on_changed(
        &self,
        target: &mut InspectorTarget,
        _: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        target.set("Doubled", target.get::<i64>("Count")? * 2)?;
        Ok(())
    }

    fn frame_bounds(
        &self,
        target: &InspectorTarget,
    ) -> Result<Option<Aabb3D>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Some(Aabb3D::from_center_half_extents(
            [0.0, target.get("Count")?, 0.0].into(),
            [1.0; 3].into(),
        )))
    }
}
