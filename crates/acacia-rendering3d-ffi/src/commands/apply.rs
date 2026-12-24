use super::Render3dCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Render3dCommand) {
    match cmd {
        Render3dCommand::SetCamera3D { entity, data } => {
            if world.is_alive(entity)
                && let Ok(cam) = crate::camera::camera_from_ffi(data)
            {
                world.add_component(entity, cam);
            }
        }
        Render3dCommand::CutCamera3D { entity } => {
            if world.is_alive(entity)
                && world.get_component::<acacia_render3d::Camera3D>(entity).is_some()
                && let Some(store) = world.get_resource_mut::<acacia_render::ViewHistoryStore>()
            {
                store.cut_camera(entity);
            }
        }
        Render3dCommand::SetCameraOverlayStack { entity, overlays } => {
            if world.is_alive(entity) {
                ensure_camera_overlay_stack(world).set_overlays(entity, overlays);
            }
        }
        Render3dCommand::AddCameraOverlay { entity, overlay } => {
            if world.is_alive(entity) && world.is_alive(overlay) {
                ensure_camera_overlay_stack(world).add_overlay(entity, overlay);
            }
        }
        Render3dCommand::RemoveCameraOverlay { entity, overlay } => {
            if world.is_alive(entity) {
                ensure_camera_overlay_stack(world).remove_overlay(entity, overlay);
            }
        }
        Render3dCommand::ClearCameraOverlayStack { entity } => {
            if world.is_alive(entity) {
                ensure_camera_overlay_stack(world).clear(entity);
            }
        }
        Render3dCommand::SetLight { entity, data } => {
            if world.is_alive(entity) && crate::light::validate_light(&data).is_ok() {
                crate::light::write_light(world, entity, &data);
            }
        }
        Render3dCommand::SetMeshRenderer { entity, data } => {
            if world.is_alive(entity) {
                crate::mesh_renderer::write_mesh_renderer(world, entity, &data);
            }
        }
        Render3dCommand::SetMeshFilter { entity, data } => {
            if world.is_alive(entity) {
                crate::mesh_renderer::write_mesh_filter(world, entity, &data);
            }
        }
        Render3dCommand::SetBillboardRenderer { entity, data } => {
            if world.is_alive(entity) {
                crate::mesh_renderer::write_billboard_renderer(world, entity, &data);
            }
        }
        Render3dCommand::SetDecal { entity, data } => {
            if world.is_alive(entity) {
                crate::mesh_renderer::write_decal(world, entity, &data);
            }
        }
        Render3dCommand::EditMaterialOverrides { entity, edit } => {
            if world.is_alive(entity)
                && let Some(overrides) = world.get_component_mut::<acacia_render3d::MaterialOverrides>(entity)
            {
                edit.apply(overrides);
            }
        }
    }
}

fn ensure_camera_overlay_stack(world: &mut acacia_ecs::World) -> &mut acacia_render3d::CameraOverlayStack {
    if world.get_resource::<acacia_render3d::CameraOverlayStack>().is_none() {
        world.insert_resource(acacia_render3d::CameraOverlayStack::default());
    }
    world.resource_mut::<acacia_render3d::CameraOverlayStack>()
}

#[cfg(test)]
#[path = "../tests/commands/apply.rs"]
mod tests;
