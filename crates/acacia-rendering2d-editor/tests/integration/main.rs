extern crate acacia_rendering2d_editor;

mod camera_status;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(acacia_rendering2d_editor::register);
}
