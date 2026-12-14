use acacia_rendering_editor as _;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(acacia_rendering_editor::register);
}

mod present;
mod runtime_present;
