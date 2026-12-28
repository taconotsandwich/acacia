use acacia_app::App;
use acacia_editor_runtime::presenter::PlayAdapter;

use crate::graphics::install_play_device;

#[test]
fn install_play_device_propagates_manifest_graphics_error() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("test-project.acaprj"), "not = [valid").unwrap();
    let mut app = App::new();
    let result = install_play_device(&mut app, temp.path(), PlayAdapter::Project);
    let Err(error) = result else {
        panic!("malformed project manifest must fail play device initialization");
    };
    assert!(
        error
            .to_string()
            .contains("failed to load project manifest for graphics"),
        "{error}"
    );
}
