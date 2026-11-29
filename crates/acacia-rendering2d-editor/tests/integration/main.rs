extern crate acacia_rendering2d_editor;

mod camera_status;

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_rendering2d_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
