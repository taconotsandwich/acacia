const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;

fn fixture_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../acacia-script-cs/tests/fixtures/ScriptTestAssembly")
}

static BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn build_and_get_paths() -> (std::path::PathBuf, std::path::PathBuf) {
    static PATHS: OnceLock<(std::path::PathBuf, std::path::PathBuf)> = OnceLock::new();
    PATHS
        .get_or_init(|| {
            retain_managed_pinvoke_exports();

            let _guard = BUILD_LOCK
                .get_or_init(|| Mutex::new(()))
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());

            let dir = fixture_dir();
            let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
                .expect("prepare pinned .NET SDK for ScriptTestAssembly");
            let status = dotnet
                .command_in(&dir)
                .arg("build")
                .arg("-c")
                .arg("Release")
                .arg("-p:AcaciaEditor=true")
                .status()
                .expect("failed to run dotnet build");
            assert!(
                status.success(),
                "dotnet build of ScriptTestAssembly failed"
            );

            let bin = engine_dll_path().parent().unwrap().to_path_buf();
            let dll = bin.join("ScriptTestAssembly.dll");
            let config = bin.join("ScriptTestAssembly.runtimeconfig.json");
            dotnet
                .write_hostfxr_marker(&config)
                .expect("record pinned hostfxr for ScriptTestAssembly");
            (dll, config)
        })
        .clone()
}

fn engine_dll_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/dotnet/bin/ScriptTestAssembly")
        .join("Release")
        .join("net10.0")
        .join("Acacia.Engine.dll")
}

fn emit_woven_metadata_for_assemblies(
    assembly_dll: &Path,
    output_name: &str,
    include_package: bool,
) -> std::path::PathBuf {
    let _guard = BUILD_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let weaver = workspace
        .join("dotnet")
        .join("Acacia")
        .join("Weaver")
        .join("Acacia.Weaver.csproj");
    let output = workspace
        .join("target/dotnet/obj/ScriptTestAssembly")
        .join(output_name);
    let rust_output = output.join("rust");
    let bin_output = output.join("bin");
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .expect("prepare pinned .NET SDK for Weaver metadata extraction");
    let mut command = dotnet.command_in(&workspace);
    command
        .arg("run")
        .arg("-c")
        .arg("Release")
        .arg("--project")
        .arg(weaver)
        .arg("--")
        .arg("--metadata")
        .arg("--assembly")
        .arg(assembly_dll);
    let package_dll = assembly_dll.with_file_name("ScriptPackageAssembly.dll");
    if include_package {
        if package_dll.is_file() {
            command.arg("--assembly").arg(package_dll);
        }
        // A project's assembly list ends with the engine, whose packages declare tasks.
        command.arg("--assembly").arg(engine_dll_path());
    }
    let status = command
        .arg("--rust-output-dir")
        .arg(&rust_output)
        .arg("--binary-output-dir")
        .arg(&bin_output)
        .status()
        .expect("failed to run Weaver metadata extraction");
    assert!(
        status.success(),
        "Weaver metadata extraction must accept the exact woven fixture"
    );
    assert!(rust_output.join("script_fields.rs").is_file());
    assert!(bin_output.join("field_map.bin").is_file());
    assert!(bin_output.join("behavior_manifest.json").is_file());
    assert!(bin_output.join("data_manifest.json").is_file());
    assert!(bin_output.join("descriptor_manifest.json").is_file());
    assert!(bin_output.join("behavior_task_manifest.json").is_file());
    bin_output
}

fn emit_woven_metadata(assembly_dll: &Path, output_name: &str) -> std::path::PathBuf {
    emit_woven_metadata_for_assemblies(assembly_dll, output_name, true)
}

fn woven_metadata_dir(assembly_dll: &Path) -> std::path::PathBuf {
    static BIN_OUTPUT: OnceLock<std::path::PathBuf> = OnceLock::new();
    BIN_OUTPUT
        .get_or_init(|| emit_woven_metadata(assembly_dll, "aggregate-lifecycle-field-map"))
        .clone()
}

fn woven_field_map_entries(assembly_dll: &Path) -> Vec<FieldBlobEntry> {
    static ENTRIES: OnceLock<Vec<FieldBlobEntry>> = OnceLock::new();
    ENTRIES
        .get_or_init(|| {
            acacia_scripting_core::field_map::load_field_map(
                &woven_metadata_dir(assembly_dll).join("field_map.bin"),
            )
            .expect("field_map.bin emitted for the woven fixture must load")
            .script_types
        })
        .clone()
}


/// CoreCLR can be initialized only once per process, and cargo runs every test
/// in this binary in the same process. Build the fixtures and initialize one
/// host on first use, then share it — re-initializing returns hostfxr
/// `0x80008081` (HostApiUnsupportedScenario).
fn shared_host() -> &'static CoreClrHost {
    static HOST: OnceLock<CoreClrHost> = OnceLock::new();
    HOST.get_or_init(|| {
        let (_, config) = build_and_get_paths();
        CoreClrHost::init(&config, ManagedHostKind::Editor)
            .expect("CoreCLR host init should succeed")
    })
}


/// Serialize the managed tests. They share one CoreCLR runtime and touch
/// process-global state (the asset-database path and the managed `DataBridge`
/// cache), so they must not run concurrently.
fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}


fn proxy_dispatcher(runtime: &CoreClrRuntime, assembly_dll: &Path) -> ScriptDispatcher {
    // SAFETY: `ProxyDispatchPacket` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature and the shared runtime stays loaded.
    let dispatch_packet: acacia_script_cs::dispatch::ManagedScriptDispatchPacketFn = unsafe {
        runtime.get_function_pointer(
            assembly_dll,
            "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
            "ProxyDispatchPacket",
        )
    }
    .expect("ProxyDispatchPacket must be resolvable");
    ScriptDispatcher {
        dispatch_packet: Some(dispatch_packet),
    }
}

/// Give `world` the managed dispatcher and script storage. These worlds run
/// scripts without `ScriptingPlugin`, so this registers the enabled packages'
/// component probes, hooks and asset handlers as its `build` does.
fn insert_dispatcher(world: &mut World, dispatcher: ScriptDispatcher) {
    acacia_script_cs::package_ffi::register();
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ManagedScriptStore::new());
    acacia_script_cs::systems::install_script_teardown_observer(world);
    acacia_script_cs::systems::install_script_activity_observer(world);
}
