#![cfg(feature = "dotnet")]

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use acacia_scripting::hosting::nativeaot::NativeAotRuntime;

static BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn build_nativeaot() -> std::path::PathBuf {
    let _guard = BUILD_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .expect("nativeaot hosting build lock must not be poisoned");

    let engine_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("dotnet")
        .join("Acacia")
        .join("Engine");

    let output_dir = std::env::temp_dir().join("acacia_nativeaot_test");

    let builder =
        acacia_scripting_build::NativeAotBuilder::new(engine_dir.join("Acacia.Engine.csproj"))
            .output_dir(&output_dir);

    match builder.build() {
        Ok(path) => path,
        Err(e) => panic!("NativeAOT build failed: {}", e),
    }
}

#[test]
#[ignore]
fn nativeaot_build_produces_library() {
    let lib = build_nativeaot();
    assert!(lib.exists(), "NativeAOT library should exist at {:?}", lib);
}

#[test]
#[ignore]
fn nativeaot_load_and_init() {
    let lib = build_nativeaot();
    let runtime = NativeAotRuntime::load(&lib).expect("should load NativeAOT library");
    let (dispatcher, data_dispatcher) = runtime.initialize().expect("managed init should succeed");
    assert!(dispatcher.on_start.is_some());
    assert!(dispatcher.on_update.is_some());
    assert!(dispatcher.on_fixed_update.is_some());
    assert!(dispatcher.on_late_update.is_some());
    assert!(dispatcher.on_destroy.is_some());
    assert!(data_dispatcher.load.is_some());
    assert!(data_dispatcher.evict.is_some());
    assert!(data_dispatcher.reload.is_some());
}

#[test]
#[ignore]
fn nativeaot_version() {
    let lib = build_nativeaot();
    let runtime = NativeAotRuntime::load(&lib).unwrap();
    let version = unsafe { (runtime.version)() };
    assert_eq!(version, 1);
}

#[test]
fn nativeaot_load_nonexistent() {
    let result = NativeAotRuntime::load(Path::new("/nonexistent/lib.dylib"));
    assert!(result.is_err());
}
