use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use acacia_ecs::World;
use acacia_script_cs::ffi::world_ptr::enter_world;
use acacia_script_cs::hosting::abi::{MANAGED_ABI_V1, ManagedHostKind};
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

struct EngineMetadata {
    _output_dir: tempfile::TempDir,
    field_map: PathBuf,
}

// A real build always ships the Weaver's paired metadata and the host exports its
// path before opening the library. The engine registers its own scripts, so a
// native registration batch cannot close without it, even with no project scripts.
fn emit_engine_metadata() -> EngineMetadata {
    let _guard = BUILD_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .expect("nativeaot hosting build lock must not be poisoned");

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .expect("prepare pinned .NET SDK for Weaver metadata extraction");
    let status = dotnet
        .command_in(&workspace)
        .args(["build", "-c", "Release"])
        .arg(workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj"))
        .status()
        .expect("failed to build the engine assembly");
    assert!(status.success(), "the engine assembly must build");

    let output_dir = tempfile::Builder::new()
        .prefix("acacia-nativeaot-metadata-")
        .tempdir()
        .expect("create isolated Weaver metadata directory");
    let binary_output = output_dir.path().join("bin");
    let status = dotnet
        .command_in(&workspace)
        .args(["run", "-c", "Release", "--project"])
        .arg(workspace.join("dotnet/Acacia/Weaver/Acacia.Weaver.csproj"))
        .args(["--", "--metadata", "--assembly"])
        .arg(workspace.join("target/dotnet/bin/Acacia.Engine/Release/net10.0/Acacia.Engine.dll"))
        .arg("--rust-output-dir")
        .arg(output_dir.path().join("rust"))
        .arg("--binary-output-dir")
        .arg(&binary_output)
        .status()
        .expect("failed to run Weaver metadata extraction");
    assert!(
        status.success(),
        "Weaver metadata extraction must accept the engine assembly"
    );
    let field_map = binary_output.join("field_map.bin");
    assert!(field_map.is_file(), "Weaver must emit field_map.bin");
    assert!(
        binary_output.join("behavior_manifest.json").is_file(),
        "Weaver must emit the paired behavior manifest"
    );
    EngineMetadata {
        _output_dir: output_dir,
        field_map,
    }
}

struct ScopedEnvironmentVariable {
    name: &'static str,
    previous: Option<std::ffi::OsString>,
}

impl ScopedEnvironmentVariable {
    fn set(name: &'static str, value: &std::ffi::OsStr) -> Self {
        let previous = std::env::var_os(name);
        // FIXME: Audit that the environment access only happens in single-threaded code.
        unsafe { std::env::set_var(name, value) };
        Self { name, previous }
    }
}

impl Drop for ScopedEnvironmentVariable {
    fn drop(&mut self) {
        if let Some(previous) = &self.previous {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::set_var(self.name, previous) };
        } else {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::remove_var(self.name) };
        }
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

// The managed probes look these up on the main program handle. Only Linux test
// binaries export `acacia_*` from build.rs; elsewhere an unreferenced symbol is
// dead-stripped, the probes come back false, and initialization silently takes
// the managed-only branch that no real host uses.
fn retain_native_registration_exports() {
    type FfiScriptTypeId = acacia_script_cs::types::FfiScriptTypeId;
    type StatusCode = acacia_script_cs::StatusCode;

    std::hint::black_box(
        acacia_script_cs::acacia_ffi_main_program_marker as extern "C" fn() -> u32,
    );
    std::hint::black_box(
        acacia_script_cs::acacia_get_last_error as unsafe extern "C" fn(*mut u8, i32) -> i32,
    );
    std::hint::black_box(acacia_script_cs::acacia_clear_error as extern "C" fn());
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_registration_begin
            as extern "C" fn() -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_registration_commit
            as extern "C" fn() -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_register_type
            as unsafe extern "C" fn(FfiScriptTypeId, u64, *const u8, i32, u16) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_set_execution_order
            as extern "C" fn(FfiScriptTypeId, i32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_set_required_components
            as unsafe extern "C" fn(FfiScriptTypeId, *const u64, i32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_script_set_lifecycle_descriptor
            as unsafe extern "C" fn(
                FfiScriptTypeId,
                u16,
                u8,
                *const u64,
                i32,
                *const u64,
                i32,
            ) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::script::acacia_field_map_load
            as unsafe extern "C" fn(*const u8, i32) -> StatusCode,
    );
    std::hint::black_box(
        acacia_script_cs::ffi::data_asset::acacia_data_register_type
            as unsafe extern "C" fn(u64, *const u8, i32) -> StatusCode,
    );
}

#[test]
#[ignore = "publishes an engine NativeAOT library end-to-end (dotnet + ILC); run through the \
            acacia-script-cs NativeAOT breadth step"]
fn nativeaot_load_and_init() {
    retain_native_registration_exports();
    let metadata = emit_engine_metadata();
    let _field_map_path = ScopedEnvironmentVariable::set(
        "ACACIA_MANAGED_FIELD_MAP_PATH",
        metadata.field_map.as_os_str(),
    );
    let build = build_nativeaot();
    let runtime = NativeAotRuntime::load(&build.library).expect("should load NativeAOT library");
    let mut world = World::new();
    let (data_dispatcher, dispatcher) = enter_world(&mut world, |_| {
        let (dispatcher, data_dispatcher) = runtime
            .initialize(ManagedHostKind::Player)
            .expect("managed init should succeed");
        (data_dispatcher, dispatcher)
    })
    .expect("no world is bound");
    assert!(
        world
            .get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
            .is_some(),
        "NativeAOT initialization must load the Weaver-authored field map"
    );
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
