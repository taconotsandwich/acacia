const TEST_LAYOUT_FINGERPRINT: u64 = 0x889b_f4eb_3dbf_c7f3;

fn fixture_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("ScriptTestAssembly")
}

static BUILD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn build_and_get_paths() -> (std::path::PathBuf, std::path::PathBuf) {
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
    if include_package && package_dll.is_file() {
        command.arg("--assembly").arg(package_dll);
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

#[test]
fn woven_fixture_emits_complete_weaver_metadata() {
    let (assembly_dll, _) = build_and_get_paths();
    let metadata_dir = woven_metadata_dir(&assembly_dll);
    let field_map = acacia_scripting_core::field_map::load_named_field_map(&metadata_dir)
        .expect("load paired Weaver metadata for the exact woven fixture");
    assert!(field_map
        .get_by_name("ScriptTestAssembly.AggregateLifecycleScript")
        .is_some());
    assert!(field_map
        .get_by_name("ScriptPackageAssembly.ReferencedPackageScript")
        .is_some());

    let descriptors: acacia_api_manifest::DescriptorManifest = serde_json::from_slice(
        &std::fs::read(metadata_dir.join("descriptor_manifest.json")).unwrap(),
    )
    .expect("the generated and woven C# descriptors must satisfy the editor's Rust contract");
    descriptors.validate().unwrap();
    use acacia_api_desc::ComponentDimension;
    for (name, dimension) in [
        ("AwakeFieldReader", ComponentDimension::Any),
        ("Descriptor2DScript", ComponentDimension::Requires2D),
        ("PlayerMover", ComponentDimension::Requires3D),
    ] {
        let descriptor = descriptors
            .components
            .iter()
            .find(|descriptor| {
                descriptor.key.as_str()
                    == format!("script://GameAssembly/ScriptTestAssembly.{name}")
            })
            .unwrap_or_else(|| panic!("missing descriptor for {name}"));
        assert_eq!(descriptor.dimension, dimension, "{name}");
        assert!(
            !descriptor.fields.is_empty(),
            "{name} must retain editable fields"
        );
    }
}

fn script_layout_fingerprint(world: &World, type_id: ScriptTypeId) -> u64 {
    world
        .resource::<FieldMapResource>()
        .get_by_id(type_id.0)
        .expect("registered script field metadata")
        .layout_fingerprint
}

fn insert_script_field_metadata(world: &mut World, field_map: FieldMapResource) {
    let mut reference_fields = ScriptReferenceFieldRegistry::new();
    acacia_scripting_core::field_map::replace_script_reference_fields(
        &mut reference_fields,
        None,
        &field_map,
    )
    .expect("woven field metadata must define an unambiguous reference contract");
    world.insert_resource(field_map);
    world.insert_resource(reference_fields);
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScriptStorageSnapshot {
    blob: Vec<u8>,
    dynamic: Vec<(String, Option<Vec<u8>>)>,
}

fn script_storage_snapshot(
    world: &World,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
    field_entry: &FieldBlobEntry,
) -> ScriptStorageSnapshot {
    let store = world.resource::<ManagedScriptStore>();
    let blob = store
        .get(entity, type_id)
        .expect("managed script storage must be present")
        .fixed_fields()
        .to_vec();
    let fields = store.dynamic_fields(entity);
    let dynamic = field_entry
        .dynamic_fields
        .iter()
        .map(|entry| {
            (
                entry.name.clone(),
                fields
                    .and_then(|values| values.get(type_id.0, &entry.name))
                    .map(|value| value.bytes.clone()),
            )
        })
        .collect();

    ScriptStorageSnapshot { blob, dynamic }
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

#[test]
fn string_resolved_managed_types_resolve_through_the_production_host() {
    use acacia_script_cs::data_dispatch::DataLoadFn;
    use acacia_script_cs::dispatch::{ManagedPlayEnterFn, ManagedScriptDispatchPacketFn};
    use acacia_script_cs::hosting::reload::GetReloadModeFn;

    let (project_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let engine_dll = engine_dll_path();
    let bootstrap_type = format!(
        "{}, ScriptTestAssembly",
        managed_types::GENERATED_RUNTIME_BOOTSTRAP
    );
    // Each pin resolves its entry point as its exact native signature and
    // drops the pointer without calling it.
    macro_rules! pin {
        ($assembly:expr, $type_name:expr, $method_name:expr, $signature:ty) => {{
            let (assembly, type_name) = ($assembly, $type_name);
            let resolved: Result<$signature, _> =
                // SAFETY: `$signature` is the exact native type of each pinned entry point (the
                // same alias the production host resolves that method with), and `runtime` belongs
                // to the static shared host, which never unloads; the pointer is only checked for
                // resolution and then dropped uncalled.
                unsafe { runtime.get_function_pointer(assembly, type_name, $method_name) };
            if let Err(error) = resolved {
                panic!(
                    "managed type pin {type_name} did not resolve from {}: {error}",
                    assembly.display()
                );
            }
        }};
    }
    pin!(&engine_dll, managed_types::NATIVE_ENTRY, "GetVersion", ManagedVersionFn);
    pin!(
        &engine_dll,
        managed_types::SCRIPT_BRIDGE,
        "DispatchPacket",
        ManagedScriptDispatchPacketFn
    );
    pin!(&engine_dll, managed_types::DATA_BRIDGE, "LoadDataAsset", DataLoadFn);
    pin!(&engine_dll, managed_types::RELOAD_BRIDGE, "GetReloadMode", GetReloadModeFn);
    pin!(&engine_dll, managed_types::PLAY_MODE_RUNTIME, "Enter", ManagedPlayEnterFn);
    pin!(&project_dll, bootstrap_type.as_str(), "NativeVersion", ManagedVersionFn);
}

#[test]
fn built_editor_engine_reports_the_editor_managed_abi_handshake() {
    let _serial = serial();
    let host = shared_host();
    let engine_dll = engine_dll_path();
    assert!(
        engine_dll.is_file(),
        "editor-flavored engine assembly must exist at {}",
        engine_dll.display()
    );
    // SAFETY: `GetVersion` is an `[UnmanagedCallersOnly]` method with exactly
    // this signature and the shared runtime stays loaded.
    let get_version: ManagedVersionFn = unsafe {
        host.runtime()
            .get_function_pointer(&engine_dll, managed_types::NATIVE_ENTRY, "GetVersion")
    }
    .expect("Acacia.Engine.NativeEntry.GetVersion must resolve from the built engine");

    assert_eq!(
        // SAFETY: `get_version` is `NativeEntry.GetVersion`, resolved above as `ManagedVersionFn`,
        // its exact argument-free native signature, from the static shared host that never unloads;
        // the call passes no pointers and only returns the managed ABI handshake value.
        unsafe { get_version() },
        MANAGED_ABI_V1 | MANAGED_ABI_EDITOR_CAPABILITY
    );
}

/// Serialize the managed tests. They share one CoreCLR runtime and touch
/// process-global state (the asset-database path and the managed `DataBridge`
/// cache), so they must not run concurrently.
fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Bootstrap the generated managed test serializer via
/// `TestHelper.InitializeTestSerialization` so reload/serialization tests can
/// round-trip node assets through the managed `DataBridge`. The shared host runs
/// one CoreCLR runtime for the whole binary, so this runs exactly once.
fn initialize_test_serialization(runtime: &CoreClrRuntime, assembly_dll: &Path) {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let bootstrap_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
        // SAFETY: `InitializeTestSerialization` is an `[UnmanagedCallersOnly]`
        // method with exactly this signature and the shared runtime stays
        // loaded.
        let init: TestSerializationInitFn = unsafe {
            runtime.get_function_pointer(
                assembly_dll,
                bootstrap_type,
                "InitializeTestSerialization",
            )
        }
        .expect("TestHelper.InitializeTestSerialization must be resolvable");
        // SAFETY: `init` is `TestHelper.InitializeTestSerialization`, resolved just above as the
        // argument-free `TestSerializationInitFn` from the static shared runtime; it takes no
        // pointers, and `INIT` runs it once for the process as the shared serializer bootstrap
        // expects.
        let rc = unsafe { init() };
        assert_eq!(rc, 0, "generated test serializer initialization failed");
    });
}

#[test]
fn entry_and_package_generated_serializers_compose() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    initialize_test_serialization(runtime, &assembly_dll);
    // SAFETY: `VerifyEntryPackageSerializerComposition` is an
    // `[UnmanagedCallersOnly]` method with exactly this signature and the
    // shared runtime stays loaded.
    let verify: VerifySerializerCompositionFn = unsafe {
        runtime.get_function_pointer(
            &assembly_dll,
            "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
            "VerifyEntryPackageSerializerComposition",
        )
    }
    .expect("entry/package serializer composition helper must resolve");
    // SAFETY: `verify` is `TestHelper.VerifyEntryPackageSerializerComposition`, resolved just above
    // as the argument-free `VerifySerializerCompositionFn` from the static shared runtime; it takes
    // no pointers and runs after `initialize_test_serialization`.
    assert_eq!(unsafe { verify() }, 0);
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

fn insert_dispatcher(world: &mut World, dispatcher: ScriptDispatcher) {
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ManagedScriptStore::new());
    acacia_script_cs::systems::install_script_teardown_observer(world);
    acacia_script_cs::systems::install_script_activity_observer(world);
}

fn setup_world_with_managed_dispatcher() -> (MutexGuard<'static, ()>, World) {
    let serial = serial();
    let engine_dll = engine_dll_path();

    let (dispatcher, data_dispatcher) = shared_host()
        .resolve_dispatchers(&engine_dll)
        .expect("managed runtime init should succeed");

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(data_dispatcher);
    world.insert_resource(ScriptTypeMap::new());
    (serial, world)
}

fn setup_world_with_fixture_dispatcher(assembly_dll: &Path) -> (MutexGuard<'static, ()>, World) {
    let serial = serial();
    let mut world = World::new();
    insert_dispatcher(
        &mut world,
        proxy_dispatcher(shared_host().runtime(), assembly_dll),
    );
    world.insert_resource(ScriptTypeMap::new());
    (serial, world)
}
