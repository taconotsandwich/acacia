use acacia_editor_shaders as _;
use acacia_environment3d_editor as _;
use acacia_rendering3d_editor as _;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_rendering_editor::register(registry);
        acacia_rendering3d_editor::register(registry);
        acacia_environment3d_editor::register(registry);
    });
}

mod capture_convergence;
