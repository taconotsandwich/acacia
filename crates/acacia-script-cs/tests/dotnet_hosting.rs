#![cfg(feature = "dotnet")]

use std::path::Path;
use std::sync::OnceLock;

use acacia_script_cs::hosting::abi::ManagedHostKind;
use acacia_script_cs::hosting::bridge::CoreClrHost;
use acacia_script_cs::hosting::hostfxr::{Hostfxr, discover_hostfxr, discover_hostfxr_in};
use acacia_script_cs::hosting::runtime::CoreClrRuntime;

fn build_test_assembly() -> std::path::PathBuf {
    static ASSEMBLY: OnceLock<std::path::PathBuf> = OnceLock::new();
    ASSEMBLY
        .get_or_init(|| {
            let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("fixtures")
                .join("TestAssembly");

            let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
                .expect("pinned dotnet SDK must be available");
            let status = dotnet
                .command_in(&fixture_dir)
                .arg("build")
                .arg("-c")
                .arg("Release")
                .status()
                .expect("failed to run dotnet build");

            assert!(status.success(), "dotnet build failed");

            let runtime_config = runtime_config_path();
            dotnet
                .write_hostfxr_marker(&runtime_config)
                .expect("write exact hostfxr marker");

            runtime_config.with_file_name("TestAssembly.dll")
        })
        .clone()
}

fn runtime_config_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/dotnet/bin/TestAssembly")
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
            let hostfxr = Hostfxr::load(
                &discover_hostfxr(config.parent().expect("runtime config has a directory"))
                    .expect("hostfxr must be discoverable"),
            )
            .expect("hostfxr must load");
            let runtime = CoreClrRuntime::init(&hostfxr, &config).expect("runtime init should succeed");
            (hostfxr, runtime)
        })
        .1
}

#[test]
fn discover_hostfxr_uses_exact_recorded_path() {
    let dir = tempfile::tempdir().unwrap();
    let recorded = dir.path().join("sdk").join(hostfxr_lib_name_for_test());
    std::fs::create_dir_all(recorded.parent().unwrap()).unwrap();
    std::fs::write(&recorded, b"hostfxr").unwrap();
    std::fs::write(
        dir.path().join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE),
        format!("{}\n", recorded.display()),
    )
    .unwrap();

    assert_eq!(discover_hostfxr(dir.path()).unwrap(), recorded.canonicalize().unwrap());
}

#[test]
fn coreclr_host_explicit_path_does_not_consult_the_runtime_marker() {
    let dir = tempfile::tempdir().unwrap();
    let runtime_config = dir.path().join("Game.runtimeconfig.json");
    std::fs::write(&runtime_config, b"{}").unwrap();
    let recorded = dir.path().join("recorded").join(hostfxr_lib_name_for_test());
    std::fs::create_dir_all(recorded.parent().unwrap()).unwrap();
    std::fs::write(&recorded, b"recorded hostfxr").unwrap();
    std::fs::write(
        dir.path().join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE),
        format!("{}\n", recorded.display()),
    )
    .unwrap();
    let explicit = dir.path().join("recipient").join(hostfxr_lib_name_for_test());

    let error = match CoreClrHost::init_with_hostfxr(&runtime_config, &explicit, ManagedHostKind::Editor) {
        Ok(_) => panic!("missing explicit hostfxr must not initialize CoreCLR"),
        Err(error) => error,
    };

    let message = error.to_string();
    assert!(message.contains(&explicit.display().to_string()));
    assert!(!message.contains(&recorded.display().to_string()));
}

#[test]
fn load_hostfxr_succeeds() {
    build_test_assembly();
    let config = runtime_config_path();
    let path = discover_hostfxr(config.parent().expect("runtime config has a directory")).unwrap();
    let _hostfxr = Hostfxr::load(&path).expect("should load hostfxr");
}

#[test]
fn discover_hostfxr_prefers_bundled_app_dir() {
    // A self-contained publish drops `libhostfxr` next to the runtime config;
    // discovery must resolve that bundled copy before any host-installed runtime.
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let bundled = dir.join(hostfxr_lib_name_for_test());
    std::fs::write(&bundled, b"stub").expect("write stub hostfxr");
    let recorded = dir.join("other").join(hostfxr_lib_name_for_test());
    std::fs::create_dir_all(recorded.parent().unwrap()).unwrap();
    std::fs::write(&recorded, b"recorded").unwrap();
    std::fs::write(
        dir.join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE),
        format!("{}\n", recorded.display()),
    )
    .unwrap();
    let resolved = discover_hostfxr(dir).expect("bundled hostfxr should resolve");
    assert_eq!(resolved, bundled);
}

#[test]
fn discover_hostfxr_rejects_malformed_marker() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE),
        "relative/hostfxr\nsecond-line\n",
    )
    .unwrap();

    assert!(discover_hostfxr(dir.path()).is_err());
}

#[test]
fn discover_hostfxr_rejects_missing_recorded_library() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing").join(hostfxr_lib_name_for_test());
    std::fs::write(
        dir.path().join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE),
        format!("{}\n", missing.display()),
    )
    .unwrap();

    assert!(discover_hostfxr(dir.path()).is_err());
}

#[test]
fn discover_hostfxr_tooling_probe_uses_explicit_dotnet_root() {
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .expect("pinned dotnet SDK must be available");

    assert_eq!(
        discover_hostfxr_in(dotnet.root()).unwrap().canonicalize().unwrap(),
        dotnet.hostfxr_path().unwrap().canonicalize().unwrap()
    );
}

#[test]
fn discover_hostfxr_has_no_implicit_system_fallback() {
    let dir = tempfile::tempdir().unwrap();
    assert!(discover_hostfxr(dir.path()).is_err());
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

    // SAFETY: `Pong` is an `[UnmanagedCallersOnly]` method with exactly this
    // signature, takes only plain values, and the shared runtime stays loaded.
    let pong: extern "C" fn() -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_path, "TestAssembly.TestClass, TestAssembly", "Pong") }
            .expect("should find Pong");

    assert_eq!(pong(), 42);
}

#[test]
fn call_managed_add() {
    let assembly_path = build_test_assembly();
    let runtime = shared_runtime();

    // SAFETY: `Add` is an `[UnmanagedCallersOnly]` method with exactly this
    // signature, takes only plain values, and the shared runtime stays loaded.
    let add: extern "C" fn(i32, i32) -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_path, "TestAssembly.TestClass, TestAssembly", "Add") }
            .expect("should find Add");

    assert_eq!(add(3, 4), 7);
}

/// CoreCLR takes `DOTNET_MODIFIABLE_ASSEMBLIES` only from the process
/// environment, and no host writes it any more: a cargo test process gets it
/// from `.cargo/config.toml`, and a runtime it starts can apply hot-reload
/// metadata updates.
#[test]
fn a_cargo_test_runtime_applies_metadata_updates() {
    assert_eq!(std::env::var("DOTNET_MODIFIABLE_ASSEMBLIES").as_deref(), Ok("debug"));
    let assembly_path = build_test_assembly();
    let runtime = shared_runtime();

    // SAFETY: `MetadataUpdatesSupported` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, and the shared runtime stays loaded.
    let supported: extern "C" fn() -> i32 = unsafe {
        runtime.get_function_pointer(
            &assembly_path,
            "TestAssembly.TestClass, TestAssembly",
            "MetadataUpdatesSupported",
        )
    }
    .expect("should find MetadataUpdatesSupported");

    assert_eq!(supported(), 1);
}

#[test]
fn a_null_dereference_on_a_rust_thread_is_a_managed_exception() {
    let assembly_path = build_test_assembly();
    let runtime = shared_runtime();

    // SAFETY: `CatchNullDereference` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, and the shared runtime stays loaded.
    let dereference: extern "C" fn() -> i32 = unsafe {
        runtime.get_function_pointer(
            &assembly_path,
            "TestAssembly.TestClass, TestAssembly",
            "CatchNullDereference",
        )
    }
    .expect("should find CatchNullDereference");

    assert_eq!(std::thread::spawn(move || dereference()).join().unwrap(), -1);
}

#[cfg(target_os = "linux")]
#[test]
fn a_rust_thread_leaves_its_signal_stack_to_dotnet() {
    let flags = std::thread::spawn(|| {
        let mut stack = std::mem::MaybeUninit::<libc::stack_t>::zeroed();
        // SAFETY: a null new stack only makes the call write the current one
        // to `stack`, and all zeroes is a valid `stack_t`.
        unsafe {
            assert_eq!(libc::sigaltstack(std::ptr::null(), stack.as_mut_ptr()), 0);
            stack.assume_init().ss_flags
        }
    })
    .join()
    .unwrap();
    assert_ne!(flags & libc::SS_DISABLE, 0);
}

#[cfg(target_os = "linux")]
#[test]
fn a_fault_outside_managed_code_still_ends_the_process_with_its_signal() {
    use std::os::unix::process::ExitStatusExt;

    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "fault_child", "--ignored"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.signal(), Some(libc::SIGSEGV));
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "private subprocess entry; ends its process with a fault"]
fn fault_child() {
    // SAFETY: the mapping is fresh, private and never freed. Reading it is
    // the fault under test, which ends this process.
    unsafe {
        let page = libc::mmap(
            std::ptr::null_mut(),
            1,
            libc::PROT_NONE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        assert_ne!(page, libc::MAP_FAILED);
        page.cast::<u8>().read_volatile();
    }
}

#[test]
fn assembly_not_found_error() {
    let runtime = shared_runtime();

    // SAFETY: the lookup is expected to fail, and nothing is called through
    // the result.
    let result: Result<extern "C" fn(), _> =
        unsafe { runtime.get_function_pointer(Path::new("/nonexistent/assembly.dll"), "Foo.Bar, Foo", "Baz") };
    assert!(result.is_err());
}

#[test]
fn function_not_found_error() {
    let assembly_path = build_test_assembly();
    let runtime = shared_runtime();

    // SAFETY: the lookup is expected to fail, and nothing is called through
    // the result.
    let result: Result<extern "C" fn(), _> = unsafe {
        runtime.get_function_pointer(
            &assembly_path,
            "TestAssembly.TestClass, TestAssembly",
            "NonExistentMethod",
        )
    };
    assert!(result.is_err());
}
