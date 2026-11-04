use super::*;

// Builds the sibling acacia-dylib `test-plugin` fixture (manifest name
// `test_plugin`, exports `add`/`get_value`) into the shared fixture target dir
// and returns its compiled dylib path.
//
// `CARGO_BUILD_TARGET` is cleared: the dylib path is read from the flat
// `<shared target>/debug` layout and the library is dlopen'd in this process,
// so the build must stay host-native.
pub(super) fn build_fixture() -> std::path::PathBuf {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest_dir
        .parent()
        .and_then(std::path::Path::parent)
        .expect("acacia-runtime must live under crates/");
    let fixture_dir = manifest_dir.join("../acacia-dylib/tests/fixtures/test-plugin");
    let workspace_target = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(value) => {
            let path = std::path::PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                workspace.join(path)
            }
        }
        None => workspace.join("target"),
    };
    let shared_target = workspace_target.join("fixture-plugins");

    let cargo = env!("CARGO");
    let output = std::process::Command::new(cargo)
        .args(["build", "--locked"])
        .current_dir(&fixture_dir)
        .env("CARGO_TARGET_DIR", &shared_target)
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .expect("failed to run cargo build");

    assert!(
        output.status.success(),
        "cargo build failed for test-plugin fixture:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    shared_target
        .join("debug")
        .join(acacia_dylib::dylib_filename("test-plugin"))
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
    // SAFETY: the notifier passes `name_ptr` readable for `name_len` bytes for
    // the duration of the call.
    let name_bytes = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = std::str::from_utf8(name_bytes).unwrap().to_string();
    // SAFETY: the notifier passes `path_ptr` readable for `path_len` bytes for
    // the duration of the call.
    let path_bytes = unsafe { std::slice::from_raw_parts(path_ptr, path_len as usize) };
    let path = std::str::from_utf8(path_bytes).unwrap().to_string();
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
    let registered = std::path::Path::new(&log[0].1);
    assert!(
        registered.is_absolute(),
        "registered path should be absolute, got {registered:?}"
    );
    // The managed import resolver opens the registered path, so the path must
    // name the image the registry loaded: the same file yields the same code,
    // while any other copy would load a second image with its own state.
    // SAFETY: the fixture exports get_value as extern "C" fn() -> i32, and the
    // registry and `published` keep it loaded while the pointers are compared.
    unsafe {
        let loaded = app
            .world
            .resource::<acacia_app::app::DylibRegistry>()
            .symbol_value::<extern "C" fn() -> i32>("test_plugin", b"get_value\0")
            .unwrap()
            .expect("the registry image should export get_value");
        let published =
            acacia_dylib::DynamicLibrary::load(registered).expect("registered path should load");
        let resolved = published
            .symbol_value::<extern "C" fn() -> i32>(b"get_value\0")
            .expect("the registered image should export get_value");
        assert!(
            std::ptr::fn_addr_eq(loaded, resolved),
            "registered path {registered:?} should resolve to the image the registry loaded"
        );
    }
    // With hot reload the registry loads a generation copied beside the
    // source, which leaves the source free for the next build to replace.
    // The registry publishes canonical paths, and the temp dir may sit behind
    // a symlink (macOS /var is /private/var).
    #[cfg(feature = "hot-reload")]
    {
        let plugins_dir = plugins_dir
            .canonicalize()
            .expect("plugins dir should canonicalize");
        assert_eq!(
            registered.parent(),
            Some(plugins_dir.as_path()),
            "the loaded generation should sit beside the source in the plugins dir"
        );
        assert_ne!(
            registered,
            plugins_dir.join(&filename),
            "with hot reload the registered path should be a loaded generation"
        );
    }
}
