#![cfg(feature = "dotnet")]

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use acacia_script_cs::hosting::hostfxr::{discover_hostfxr, Hostfxr};
use acacia_script_cs::hosting::runtime::CoreClrRuntime;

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

/// CoreCLR can be initialized only once per process, and cargo runs every test
/// in this binary in the same process. Initialize one runtime on first use and
/// share it — re-initializing returns hostfxr `0x80008081`
/// (HostApiUnsupportedScenario). The tests here are stateless, so they can
/// share the runtime while still running in parallel.
fn shared_runtime() -> &'static CoreClrRuntime {
    static RUNTIME: OnceLock<(Hostfxr, CoreClrRuntime)> = OnceLock::new();
    &RUNTIME
        .get_or_init(|| {
            build_test_assembly();
            let config = runtime_config_path();
            let hostfxr =
                Hostfxr::load(&discover_hostfxr(None).expect("hostfxr must be discoverable"))
                    .expect("hostfxr must load");
            let runtime =
                CoreClrRuntime::init(&hostfxr, &config).expect("runtime init should succeed");
            (hostfxr, runtime)
        })
        .1
}

#[test]
fn discover_hostfxr_succeeds() {
    let path = discover_hostfxr(None).expect("hostfxr should be discoverable");
    assert!(path.exists(), "hostfxr path should exist: {:?}", path);
}

#[test]
fn load_hostfxr_succeeds() {
    let path = discover_hostfxr(None).unwrap();
    let _hostfxr = Hostfxr::load(&path).expect("should load hostfxr");
}

#[test]
fn discover_hostfxr_prefers_bundled_app_dir() {
    // A self-contained publish drops `libhostfxr` next to the runtime config;
    // discovery must resolve that bundled copy before any host-installed runtime.
    let dir = std::env::temp_dir().join(format!("acacia-hostfxr-bundle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp app dir");
    let bundled = dir.join(hostfxr_lib_name_for_test());
    std::fs::write(&bundled, b"stub").expect("write stub hostfxr");
    let resolved = discover_hostfxr(Some(&dir)).expect("bundled hostfxr should resolve");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(resolved, bundled);
}

fn hostfxr_lib_name_for_test() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "libhostfxr.dylib"
    }
    #[cfg(target_os = "linux")]
    {
        "libhostfxr.so"
    }
    #[cfg(target_os = "windows")]
    {
        "hostfxr.dll"
    }
}

#[test]
fn init_runtime_succeeds() {
    let _runtime = shared_runtime();
}

#[test]
fn call_managed_pong() {
    let assembly_path = build_test_assembly();
    let runtime = shared_runtime();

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
    let runtime = shared_runtime();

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
    let runtime = shared_runtime();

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
    let runtime = shared_runtime();

    let result = runtime.get_function_pointer(
        &assembly_path,
        "TestAssembly.TestClass, TestAssembly",
        "NonExistentMethod",
    );
    assert!(result.is_err());
}
