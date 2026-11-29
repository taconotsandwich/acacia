//! The tween preview's binding of a 2D camera's projection.

use acacia_ecs::{Entity, World};
use acacia_tween::{TweenBindings, TweenError, TweenTarget};
use acacia_tweening_editor::tween_preview::TweenPreviewTarget;
use acacia_tweening_editor::tween_preview::bindings::TweenPreviewAdapter;

const CAMERA2D: TweenPreviewAdapter = TweenPreviewAdapter {
    package: "acacia-rendering2d",
    bind,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(CAMERA2D);
}

fn bind(
    _world: &World,
    bindings: &mut TweenBindings,
    name: &str,
    target: &TweenPreviewTarget,
    entity: Entity,
) -> Option<Result<(), TweenError>> {
    let target = match target {
        TweenPreviewTarget::CameraFieldOfView => TweenTarget::camera_field_of_view(entity),
        TweenPreviewTarget::CameraOrthographicSize => TweenTarget::camera_orthographic_size(entity),
        _ => return None,
    };
    Some(target.and_then(|target| bindings.bind_target(name, target).map(|_| ())))
}
