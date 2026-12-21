//! The tween preview's binding of a 3D camera's projection and a renderer's
//! material parameters.

use acacia_core::Color;
use acacia_ecs::{Entity, World};
use acacia_render3d::{BillboardRenderer, MeshRenderer};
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
    world: &World,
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
            bind_material(world, bindings, name, parameter, *kind, entity)
        }
        _ => return None,
    };
    Some(result)
}

fn bind_material(
    world: &World,
    bindings: &mut TweenBindings,
    name: &str,
    parameter: &str,
    kind: ValueShape,
    entity: Entity,
) -> Result<(), TweenError> {
    let mesh = world.get_component::<MeshRenderer>(entity).map(|r| r.material());
    let billboard = world.get_component::<BillboardRenderer>(entity).map(|r| r.material());
    let material = match (mesh, billboard) {
        (Some(id), None) | (None, Some(id)) => id,
        (Some(a), Some(b)) if a == b => a,
        _ => return Err(TweenError::MissingBinding),
    };
    match kind {
        ValueShape::Float => {
            bindings.bind_target(name, TweenTarget::material_float(material, parameter)?)?;
        }
        ValueShape::Vec4 => {
            bindings.bind_target(name, TweenTarget::<Vec4>::material_color(material, parameter)?)?;
        }
        ValueShape::Color => {
            bindings.bind_target(name, TweenTarget::<Color>::material_color(material, parameter)?)?;
        }
        _ => return Err(TweenError::TypeMismatch),
    }
    Ok(())
}
