extern crate acacia_rendering3d_editor;

mod camera_status;
#[cfg(feature = "tweening")]
mod tween_preview;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(acacia_rendering3d_editor::register);
}
