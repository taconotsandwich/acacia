use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use acacia_ecs::World;
use acacia_script_cs::ffi::world_ptr::enter_world;
use acacia_script_cs::hosting::abi::{MANAGED_ABI_VERSION, ManagedHostKind};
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

    let workspace = engine_dir
        .ancestors()
        .nth(3)
        .expect("the engine sits three folders below the workspace");
    let builder = acacia_scripting_build::NativeAotBuilder::new(
        engine_dir.join("Acacia.Engine.csproj"),
        &workspace.join("target"),
        "",
    )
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

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("acacia-script-cs sits two folders below the workspace");
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .expect("prepare pinned .NET SDK for Weaver metadata extraction");
    let settings = acacia_scripting_build::EngineBuildSettings {
        package_defines: "",
        editor: false,
        browser: false,
        native_aot: false,
    };
    let engine_root = settings.output_root(&workspace.join("target"));
    let output_lock = acacia_scripting_build::lock_engine_output_root(&engine_root, None, &|| false)
        .expect("lock player engine output root");
    let status = dotnet
        .command_in(workspace)
        .args(["build", "-c", "Release"])
        .arg(workspace.join("dotnet/Acacia/Engine/Acacia.Engine.csproj"))
        .args(settings.msbuild_arguments(&engine_root))
        .status()
        .expect("failed to build the engine assembly");
    drop(output_lock);
    assert!(status.success(), "the engine assembly must build");

    let output_dir = tempfile::Builder::new()
        .prefix("acacia-nativeaot-metadata-")
        .tempdir()
        .expect("create isolated Weaver metadata directory");
    let binary_output = output_dir.path().join("bin");
    let plain_root = acacia_scripting_build::WHOLE_ENGINE.output_root(&workspace.join("target"));
    let plain_lock = acacia_scripting_build::lock_engine_output_root(&plain_root, None, &|| false)
        .expect("lock plain engine output root for Weaver");
    let status = dotnet
        .command_in(workspace)
        .args(["run", "-c", "Release", "--project"])
        .arg(workspace.join("dotnet/Acacia/Weaver/Acacia.Weaver.csproj"))
        .args(["--", "--metadata", "--assembly"])
        .arg(engine_root.join("bin/Acacia.Engine/Release/net10.0/Acacia.Engine.dll"))
        .arg("--rust-output-dir")
        .arg(output_dir.path().join("rust"))
        .arg("--binary-output-dir")
        .arg(&binary_output)
        .status()
        .expect("failed to run Weaver metadata extraction");
    drop(plain_lock);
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

#[allow(unexpected_cfgs)]
mod ffi_retain {
    include!("../../../../bindings/output/ffi_retain.rs");
}

#[test]
#[ignore = "publishes an engine NativeAOT library end-to-end (dotnet + ILC); run through the \
            acacia-script-cs NativeAOT breadth step"]
fn nativeaot_load_and_init() {
    // Managed imports resolve through this test binary's main program handle.
    std::hint::black_box(acacia_script_cs::acacia_ffi_main_program_marker as extern "C" fn() -> u32);
    acacia_spline_ffi::register();
    ffi_retain::retain_generated_ffi_exports();
    let metadata = emit_engine_metadata();
    let build = build_nativeaot();
    let runtime = NativeAotRuntime::load(&build.library).expect("should load NativeAOT library");
    let mut world = World::new();
    let (data_dispatcher, dispatcher) = enter_world(&mut world, |_| {
        let (dispatcher, data_dispatcher) = runtime
            .initialize(ManagedHostKind::Player, Some(&metadata.field_map))
            .expect("managed init should succeed");
        (data_dispatcher, dispatcher)
    })
    .expect("no world is bound");
    assert!(
        world
            .get_resource::<acacia_script_fields::field_map::FieldMapResource>()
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
    let version = (runtime.version)();
    assert_eq!(version, MANAGED_ABI_VERSION);
}

#[test]
fn nativeaot_load_nonexistent() {
    let result = NativeAotRuntime::load(Path::new("/nonexistent/lib.dylib"));
    assert!(result.is_err());
}
