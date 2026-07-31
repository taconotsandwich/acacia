use super::*;

// Builds the sibling acacia-dylib `test-plugin` fixture (manifest name
// `test_plugin`, exports `add`/`get_value`) and returns its compiled dylib
// path. Mirrors crates/acacia-dylib/tests/phase_gate.rs:5-27.
//
// That path is `dylib_output_path`'s host-default `<crate dir>/target/debug`,
// and the library is dlopen'd in this process, so neither an ambient
// `CARGO_TARGET_DIR` nor an inherited `CARGO_BUILD_TARGET` may redirect the
// build out of it.
fn build_fixture() -> std::path::PathBuf {
    let fixture_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../acacia-dylib/tests/fixtures/test-plugin");

    let cargo = env!("CARGO");
    let output = std::process::Command::new(cargo)
        .arg("build")
        .current_dir(&fixture_dir)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .expect("failed to run cargo build");

    assert!(
        output.status.success(),
        "cargo build failed for test-plugin fixture:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    acacia_dylib::dylib_output_path(&fixture_dir, "test-plugin", "debug")
}

static PLUGIN_REGISTER_LOG: std::sync::Mutex<Vec<(String, String)>> =
    std::sync::Mutex::new(Vec::new());

// SAFETY: caller passes valid UTF-8 byte slices whose pointers live for the
// duration of the call (matches the real notifier contract).
unsafe extern "C" fn mock_register(
    name_ptr: *const u8,
    name_len: i32,
    path_ptr: *const u8,
    path_len: i32,
) {
    let name = std::str::from_utf8(std::slice::from_raw_parts(name_ptr, name_len as usize))
        .unwrap()
        .to_string();
    let path = std::str::from_utf8(std::slice::from_raw_parts(path_ptr, path_len as usize))
        .unwrap()
        .to_string();
    PLUGIN_REGISTER_LOG.lock().unwrap().push((name, path));
}

#[test]
fn load_native_plugins_loads_and_notifies() {
    let _fixture_guard = crate::tests::lock_native_plugin_fixture();
    let built = build_fixture();
    let filename = acacia_dylib::dylib_filename("test-plugin");

    let data_dir = tempfile::tempdir().expect("tempdir should be created");
    let plugins_dir = data_dir.path().join("plugins");
    std::fs::create_dir_all(&plugins_dir).expect("plugins dir should be created");
    std::fs::copy(&built, plugins_dir.join(&filename)).expect("dylib copy should succeed");

    let rel_path = format!("plugins/{filename}");
    let mut map = std::collections::HashMap::new();
    map.insert("test_plugin".to_string(), rel_path);

    PLUGIN_REGISTER_LOG.lock().unwrap().clear();
    let mut app = App::new();
    app.world
        .insert_resource(acacia_app::app::PluginLibraryNotifier {
            register: Some(mock_register),
            unregister: None,
        });

    load_native_plugins(&mut app, data_dir.path(), &map).unwrap();

    assert!(
        app.world
            .get_resource::<acacia_app::app::DylibRegistry>()
            .expect("DylibRegistry should exist after loading")
            .is_loaded("test_plugin"),
        "test_plugin should be loaded in the registry"
    );

    let log = PLUGIN_REGISTER_LOG.lock().unwrap();
    assert_eq!(log.len(), 1, "exactly one plugin should be registered");
    assert_eq!(log[0].0, "test_plugin");
    assert!(
        log[0].1.ends_with(&filename),
        "registered path should end with the dylib filename, got {:?}",
        log[0].1
    );
    assert!(
        std::path::Path::new(&log[0].1).is_absolute(),
        "registered path should be absolute, got {:?}",
        log[0].1
    );
}
