use acacia_ecs::World;
use acacia_editor_host::world_view::extensions::WorldViewScreenPreview;

pub(super) fn set_screen_preview(world: &mut World, target: Option<WorldViewScreenPreview>) {
    let Some(preview) = world.get_resource_mut::<acacia_ui_paint::UiScreenCameraAuthoringPreview>()
    else {
        return;
    };
    preview.clear_targets();
    if let Some(target) = target {
        preview.set_main_target(
            target.camera,
            target.rect,
            target.target_size,
            target.scale_factor,
        );
    }
}
