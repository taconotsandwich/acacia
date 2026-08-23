#![cfg(feature = "dotnet")]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use acacia_ecs::World;
use acacia_script_cs::ffi::world_ptr::enter_world_ptr;
use acacia_script_cs::hosting::abi::{ManagedHostKind, MANAGED_ABI_V1};
use acacia_script_cs::hosting::nativeaot::NativeAotRuntime;

static BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

struct NativeAotBuild {
    _output_dir: tempfile::TempDir,
    library: PathBuf,
}

fn build_nativeaot() -> NativeAotBuild {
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

    let output_dir = tempfile::Builder::new()
        .prefix("acacia-nativeaot-test-")
        .tempdir()
        .expect("create isolated NativeAOT output directory");

    let builder =
        acacia_scripting_build::NativeAotBuilder::new(engine_dir.join("Acacia.Engine.csproj"))
            .output_dir(output_dir.path());

    match builder.build() {
        Ok(library) => NativeAotBuild {
            _output_dir: output_dir,
            library,
        },
        Err(e) => panic!("NativeAOT build failed: {}", e),
    }
}

#[test]
#[ignore = "publishes an engine NativeAOT library end-to-end (dotnet + ILC); run through the \
            acacia-script-cs NativeAOT breadth step"]
fn nativeaot_build_produces_library() {
    let build = build_nativeaot();
    assert!(
        build.library.exists(),
        "NativeAOT library should exist at {:?}",
        build.library
    );
}

#[test]
#[ignore = "publishes an engine NativeAOT library end-to-end (dotnet + ILC); run through the \
            acacia-script-cs NativeAOT breadth step"]
fn nativeaot_load_and_init() {
    let build = build_nativeaot();
    let runtime = NativeAotRuntime::load(&build.library).expect("should load NativeAOT library");
    let mut world = World::new();
    let _world_guard =
        enter_world_ptr(&mut world as *mut World).expect("world pointer must be available");
    let (dispatcher, data_dispatcher) = runtime
        .initialize(ManagedHostKind::Player)
        .expect("managed init should succeed");
    assert!(dispatcher.dispatch_packet.is_some());
    assert!(data_dispatcher.load.is_some());
    assert!(data_dispatcher.evict.is_some());
    assert!(data_dispatcher.reload.is_some());
}

#[test]
#[ignore = "publishes an engine NativeAOT library end-to-end (dotnet + ILC); run through the \
            acacia-script-cs NativeAOT breadth step"]
fn nativeaot_version() {
    let build = build_nativeaot();
    let runtime = NativeAotRuntime::load(&build.library).unwrap();
    let version = unsafe { (runtime.version)() };
    assert_eq!(version, MANAGED_ABI_V1);
}

#[test]
fn nativeaot_load_nonexistent() {
    let result = NativeAotRuntime::load(Path::new("/nonexistent/lib.dylib"));
    assert!(result.is_err());
}
