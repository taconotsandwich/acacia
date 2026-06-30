use super::DomainCommand;

#[allow(unreachable_patterns)]
pub(super) fn apply(world: &mut acacia_ecs::World, cmd: DomainCommand) -> Option<DomainCommand> {
    match cmd {
        DomainCommand::SetCamera3D { entity, data } => {
            if world.is_alive(entity) {
                if let Ok(cam) = crate::ffi::camera::camera_from_ffi(data) {
                    world.add_component(entity, cam);
                }
            }
            None
        }
        DomainCommand::SetCameraOverlayStack { entity, overlays } => {
            if world.is_alive(entity) {
                ensure_camera_overlay_stack(world).set_overlays(entity, overlays);
            }
            None
        }
        DomainCommand::AddCameraOverlay { entity, overlay } => {
            if world.is_alive(entity) && world.is_alive(overlay) {
                ensure_camera_overlay_stack(world).add_overlay(entity, overlay);
            }
            None
        }
        DomainCommand::RemoveCameraOverlay { entity, overlay } => {
            if world.is_alive(entity) {
                ensure_camera_overlay_stack(world).remove_overlay(entity, overlay);
            }
            None
        }
        DomainCommand::ClearCameraOverlayStack { entity } => {
            if world.is_alive(entity) {
                ensure_camera_overlay_stack(world).clear(entity);
            }
            None
        }
        DomainCommand::SetLight { entity, data } => {
            if world.is_alive(entity) && crate::ffi::light::validate_light(&data).is_ok() {
                crate::ffi::light::write_light(world, entity, &data);
            }
            None
        }
        DomainCommand::SetMeshRenderer { entity, data } => {
            if world.is_alive(entity) {
                crate::ffi::mesh_renderer::write_mesh_renderer(world, entity, &data);
            }
            None
        }
        DomainCommand::SetMeshFilter { entity, data } => {
            if world.is_alive(entity) {
                crate::ffi::mesh_renderer::write_mesh_filter(world, entity, &data);
            }
            None
        }
        DomainCommand::SetBillboardRenderer { entity, data } => {
            if world.is_alive(entity) {
                crate::ffi::mesh_renderer::write_billboard_renderer(world, entity, &data);
            }
            None
        }
        DomainCommand::SetDecal { entity, data } => {
            if world.is_alive(entity) {
                crate::ffi::mesh_renderer::write_decal(world, entity, &data);
            }
            None
        }
        other => Some(other),
    }
}

fn ensure_camera_overlay_stack(
    world: &mut acacia_ecs::World,
) -> &mut acacia_render::CameraOverlayStack {
    if world
        .get_resource::<acacia_render::CameraOverlayStack>()
        .is_none()
    {
        world.insert_resource(acacia_render::CameraOverlayStack::default());
    }
    world.resource_mut::<acacia_render::CameraOverlayStack>()
}
