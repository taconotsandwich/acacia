#![cfg(feature = "dotnet")]

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use acacia_scripting::hosting::hostfxr::{discover_hostfxr, Hostfxr};
use acacia_scripting::hosting::runtime::CoreClrRuntime;

static BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn build_test_assembly() -> std::path::PathBuf {
    let _guard = BUILD_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .expect("test assembly build lock must not be poisoned");

    let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("TestAssembly");

    let status = std::process::Command::new("dotnet")
        .arg("build")
        .arg("-c")
        .arg("Release")
        .current_dir(&fixture_dir)
        .status()
        .expect("failed to run dotnet build");

    assert!(status.success(), "dotnet build failed");

    fixture_dir
        .join("bin")
        .join("Release")
        .join("net10.0")
        .join("TestAssembly.dll")
}

fn runtime_config_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("TestAssembly")
        .join("bin")
        .join("Release")
        .join("net10.0")
        .join("TestAssembly.runtimeconfig.json")
}

#[test]
fn discover_hostfxr_succeeds() {
    let path = discover_hostfxr().expect("hostfxr should be discoverable");
    assert!(path.exists(), "hostfxr path should exist: {:?}", path);
}

#[test]
fn load_hostfxr_succeeds() {
    let path = discover_hostfxr().unwrap();
    let _hostfxr = Hostfxr::load(&path).expect("should load hostfxr");
}

#[test]
fn init_runtime_succeeds() {
    build_test_assembly();
    let config = runtime_config_path();

    let hostfxr_path = discover_hostfxr().unwrap();
    let hostfxr = Hostfxr::load(&hostfxr_path).unwrap();
    let _runtime = CoreClrRuntime::init(&hostfxr, &config).expect("runtime init should succeed");
}

#[test]
fn call_managed_pong() {
    let assembly_path = build_test_assembly();
    let config = runtime_config_path();

    let hostfxr_path = discover_hostfxr().unwrap();
    let hostfxr = Hostfxr::load(&hostfxr_path).unwrap();
    let runtime = CoreClrRuntime::init(&hostfxr, &config).unwrap();

    let fn_ptr = runtime
        .get_function_pointer(
            &assembly_path,
            "TestAssembly.TestClass, TestAssembly",
            "Pong",
        )
        .expect("should find Pong");

    let pong: extern "C" fn() -> i32 = unsafe { std::mem::transmute(fn_ptr) };
    assert_eq!(pong(), 42);
}

#[test]
fn call_managed_add() {
    let assembly_path = build_test_assembly();
    let config = runtime_config_path();

    let hostfxr_path = discover_hostfxr().unwrap();
    let hostfxr = Hostfxr::load(&hostfxr_path).unwrap();
    let runtime = CoreClrRuntime::init(&hostfxr, &config).unwrap();

    let fn_ptr = runtime
        .get_function_pointer(
            &assembly_path,
            "TestAssembly.TestClass, TestAssembly",
            "Add",
        )
        .expect("should find Add");

    let add: extern "C" fn(i32, i32) -> i32 = unsafe { std::mem::transmute(fn_ptr) };
    assert_eq!(add(3, 4), 7);
}

#[test]
fn assembly_not_found_error() {
    build_test_assembly();
    let config = runtime_config_path();

    let hostfxr_path = discover_hostfxr().unwrap();
    let hostfxr = Hostfxr::load(&hostfxr_path).unwrap();
    let runtime = CoreClrRuntime::init(&hostfxr, &config).unwrap();

    let result = runtime.get_function_pointer(
        Path::new("/nonexistent/assembly.dll"),
        "Foo.Bar, Foo",
        "Baz",
    );
    assert!(result.is_err());
}

#[test]
fn function_not_found_error() {
    let assembly_path = build_test_assembly();
    let config = runtime_config_path();

    let hostfxr_path = discover_hostfxr().unwrap();
    let hostfxr = Hostfxr::load(&hostfxr_path).unwrap();
    let runtime = CoreClrRuntime::init(&hostfxr, &config).unwrap();

    let result = runtime.get_function_pointer(
        &assembly_path,
        "TestAssembly.TestClass, TestAssembly",
        "NonExistentMethod",
    );
    assert!(result.is_err());
}
