#[test]
fn woven_fixture_emits_complete_weaver_metadata() {
    let (assembly_dll, _) = build_and_get_paths();
    let metadata_dir = woven_metadata_dir(&assembly_dll);
    let field_map = acacia_script_fields::field_map::load_named_field_map(&metadata_dir)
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
        .get_by_id(type_id.value())
        .expect("registered script field metadata")
        .layout_fingerprint
}

fn insert_script_field_metadata(world: &mut World, field_map: FieldMapResource) {
    let mut reference_fields = ScriptReferenceFieldRegistry::new();
    acacia_script_fields::field_map::reflection::replace_script_reference_fields(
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
                    .and_then(|values| values.get(type_id.value(), &entry.name))
                    .map(|value| value.bytes.clone()),
            )
        })
        .collect();

    ScriptStorageSnapshot { blob, dynamic }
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
        get_version(),
        MANAGED_ABI_VERSION | MANAGED_ABI_EDITOR_CAPABILITY
    );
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
        let rc = init();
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
    assert_eq!(verify(), 0);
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
