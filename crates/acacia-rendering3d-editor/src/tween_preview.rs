//! The tween preview's binding of a 3D camera's projection and a renderer's
//! material properties, the latter as the renderer entity's overrides.

use acacia_core::Color;
use acacia_ecs::{Entity, World};
use acacia_render3d::MaterialPropertyKey;
use acacia_tween::{TweenBindings, TweenError, TweenTarget};
use acacia_tweening_editor::tween_preview::TweenPreviewTarget;
use acacia_tweening_editor::tween_preview::bindings::TweenPreviewAdapter;
use acacia_value::ValueShape;
use glam::Vec4;

const RENDERING3D: TweenPreviewAdapter = TweenPreviewAdapter {
    package: "acacia-rendering3d",
    bind,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(RENDERING3D);
}

fn bind(
    _world: &World,
    bindings: &mut TweenBindings,
    name: &str,
    target: &TweenPreviewTarget,
    entity: Entity,
) -> Option<Result<(), TweenError>> {
    let result = match target {
        TweenPreviewTarget::CameraFieldOfView => {
            TweenTarget::camera_field_of_view(entity).and_then(|target| bindings.bind_target(name, target).map(|_| ()))
        }
        TweenPreviewTarget::CameraOrthographicSize => TweenTarget::camera_orthographic_size(entity)
            .and_then(|target| bindings.bind_target(name, target).map(|_| ())),
        TweenPreviewTarget::Material { parameter, kind } => {
            bind_material(bindings, name, MaterialPropertyKey::new(parameter), *kind, entity)
        }
        _ => return None,
    };
    Some(result)
}

/// Bind the material property `key` of the renderer `entity`; the preview
/// writes that entity's override, and its restore clears what it set.
fn bind_material(
    bindings: &mut TweenBindings,
    name: &str,
    key: MaterialPropertyKey,
    kind: ValueShape,
    entity: Entity,
) -> Result<(), TweenError> {
    match kind {
        ValueShape::Float => {
            bindings.bind_target(name, TweenTarget::material_float(entity, key)?)?;
        }
        ValueShape::Vec4 => {
            bindings.bind_target(name, TweenTarget::<Vec4>::material_color(entity, key)?)?;
        }
        ValueShape::Color => {
            bindings.bind_target(name, TweenTarget::<Color>::material_color(entity, key)?)?;
        }
        _ => return Err(TweenError::TypeMismatch),
    }
    Ok(())
}
