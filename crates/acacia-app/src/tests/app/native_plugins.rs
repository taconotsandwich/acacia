use super::*;
use crate::app::PluginLibraryNotifier;
use std::{cell::RefCell, path::PathBuf};

thread_local! {
    static REGISTRATIONS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static REMOVALS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "C" fn register(name: *const u8, len: i32, path: *const u8, path_len: i32) {
    let name = std::str::from_utf8(std::slice::from_raw_parts(name, len as usize)).unwrap();
    let path = std::str::from_utf8(std::slice::from_raw_parts(path, path_len as usize)).unwrap();
    REGISTRATIONS.with_borrow_mut(|log| log.push((name.into(), path.into())));
}

unsafe extern "C" fn unregister(name: *const u8, len: i32) {
    let name = std::str::from_utf8(std::slice::from_raw_parts(name, len as usize)).unwrap();
    REMOVALS.with_borrow_mut(|log| log.push(name.into()));
}

fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../acacia-dylib/tests/fixtures/error-plugin/Cargo.toml");
    let output = std::process::Command::new(env!("CARGO"))
        .args(["build", "--locked", "--manifest-path"])
        .arg(manifest)
        .arg("--target-dir")
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let path = dir
        .path()
        .join("debug")
        .join(acacia_dylib::dylib_filename("error_plugin"));
    (dir, path)
}

#[test]
fn native_plugin_import_identity_survives_load_unload_and_embedding() {
    let (_directory, path) = fixture();
    let mut app = App::new();
    app.add_resource(PluginLibraryNotifier {
        register: Some(register),
        unregister: Some(unregister),
    });
    let name = app.load_dylib_plugin("math_adapter", &path).unwrap();
    assert_eq!(name, "error_plugin");
    REGISTRATIONS.with_borrow(|log| assert_eq!(log.last().unwrap().0, "math_adapter"));
    assert!(app.load_dylib_plugin("math_adapter", &path).is_err());
    app.unload_native_plugin(&name).unwrap();
    REMOVALS.with_borrow(|log| assert_eq!(log.last().unwrap(), "math_adapter"));
    #[cfg(feature = "native-plugin-embedded")]
    {
        app.register_embedded_native_plugin("math_adapter");
        REGISTRATIONS.with_borrow(|log| {
            assert_eq!(
                log.last().unwrap(),
                &("math_adapter".into(), "@main".into())
            )
        });
    }
}
