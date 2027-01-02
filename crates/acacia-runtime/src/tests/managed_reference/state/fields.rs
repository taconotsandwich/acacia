use acacia_core::engine::EntityBits;
use std::path::{Path, PathBuf};
use std::ptr;

use super::foreign::{field_offset, i32_at};
use super::*;
use acacia_binary::{Table, Value, binary_value::encode_table};
use acacia_script_cs::hosting::abi::ManagedHostKind;
use acacia_script_cs::hosting::runtime::ScriptingError;
use acacia_script_cs::{StatusCode, types::FfiScriptTypeId};
use acacia_script_fields::field_map::reflection::canonical_script_layout_fingerprint;
use acacia_script_fields::field_map::{DYNAMIC_TAG_STRING, DynamicFieldKind, FieldBlobEntry, FieldMapResource};
use acacia_script_fields::{PendingScriptFields, ScriptReferenceFieldRegistry};
use acacia_scripting_core::{
    ManagedLifecycleRegistry, ManagedScriptStore, ScriptQuarantine, ScriptTypeMap, script_host::ScriptTypeId,
};

#[cfg(not(target_arch = "wasm32"))]
const SCRIPT_NAME: &str = "ScriptTestAssembly.FieldBoundaryProbe";
#[cfg(not(target_arch = "wasm32"))]
const AUTHORED_HEALTH: i32 = 137;
#[cfg(not(target_arch = "wasm32"))]
const AUTHORED_SPEED: f32 = 2.5;
#[cfg(not(target_arch = "wasm32"))]
const AUTHORED_LABEL: &str = "reviewed-field";
#[cfg(not(target_arch = "wasm32"))]
const FIELD_EVIDENCE_MAGIC: u32 = 0x4143_4630;
#[cfg(not(target_arch = "wasm32"))]
const TARGET_FILE: &str = "field_boundary_probe_target.txt";
#[cfg(not(target_arch = "wasm32"))]
const CALLBACK_BITS: [u32; 8] = [1, 2, 4, 8, 16, 32, 64, 128];

#[cfg(not(target_arch = "wasm32"))]
struct PlaySessionGuard {
    app: acacia_app::App,
    target_marker: PathBuf,
    _evidence_dir: tempfile::TempDir,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for PlaySessionGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.target_marker);
        if crate::managed_play_is_loaded(&self.app.world) {
            let _ = crate::teardown_managed_play(&mut self.app.world);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn managed_authored_fields_match_native_storage_and_reject_invalid_boundaries() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    crate::retain_managed_pinvoke_exports();
    let scripts_dir = build_managed_reference_scripts();
    let evidence_dir = tempfile::tempdir().expect("temp field boundary evidence dir");
    let missing_export_dll = build_missing_bootstrap_export(&evidence_dir.path().join("missing-export"));

    let field_map = acacia_script_fields::field_map::load_named_field_map(scripts_dir.path())
        .expect("load Weaver metadata for FieldBoundaryProbe");
    let expected_layout = field_map
        .get_by_name(SCRIPT_NAME)
        .expect("FieldBoundaryProbe metadata")
        .clone();
    assert_eq!(expected_layout.blob_size, 8);
    assert_eq!(expected_layout.blob_alignment, 4);
    let expected_fingerprint =
        canonical_script_layout_fingerprint(&expected_layout).expect("compute canonical layout fingerprint");
    assert_ne!(expected_fingerprint, 0);
    assert_eq!(expected_layout.layout_fingerprint, expected_fingerprint);
    assert_eq!(
        expected_layout
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.type_tag, f.ecs_offset))
            .collect::<Vec<_>>(),
        [("Health", 1, 0), ("Speed", 0, 4)]
    );
    assert_eq!(
        expected_layout
            .dynamic_fields
            .iter()
            .map(|f| (f.name.as_str(), f.kind, f.element_tag, f.key_tag, f.value_tag))
            .collect::<Vec<_>>(),
        [("Label", DynamicFieldKind::Scalar, 0, 0, DYNAMIC_TAG_STRING)]
    );

    let evidence_path = evidence_dir.path().join("fields.bin");
    let target_marker = scripts_dir.path().join(TARGET_FILE);
    std::fs::write(&target_marker, evidence_path.to_str().expect("UTF-8 evidence path"))
        .expect("stage field evidence target path");

    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    crate::package_ffi::register();
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    crate::install_pending_script_attach_pass(&mut app);

    let mut session = PlaySessionGuard {
        app,
        target_marker,
        _evidence_dir: evidence_dir,
    };

    let entity = acacia_node::create_node(&mut session.app.world, acacia_node::NodeDimension::D3);
    let authored = Table::from([
        ("Health".to_owned(), Value::Integer(i64::from(AUTHORED_HEALTH))),
        ("Speed".to_owned(), Value::Float(f64::from(AUTHORED_SPEED))),
        ("Label".to_owned(), Value::String(AUTHORED_LABEL.to_owned())),
    ]);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(SCRIPT_NAME.to_owned(), encode_table(&authored).unwrap());
    PendingScriptFields::register(&mut session.app.world);
    session.app.world.add_component(entity, pending);

    crate::managed_scripts::test_support::start_managed_play(&mut session.app, scripts_dir.path());
    assert!(
        session.app.world.get_component::<PendingScriptFields>(entity).is_none(),
        "production setup must consume pending authored fields"
    );

    let type_id = ScriptTypeId::from_raw_unchecked(expected_layout.type_id);
    assert_eq!(
        decode_managed_field_observation(&evidence_path),
        (AUTHORED_HEALTH, AUTHORED_SPEED.to_bits(), AUTHORED_LABEL.to_owned())
    );
    assert_eq!(
        read_native_storage(&session.app.world, entity, type_id, &expected_layout),
        (AUTHORED_HEALTH, AUTHORED_SPEED.to_bits(), AUTHORED_LABEL.to_owned())
    );

    let swapped_fingerprint = swapped_field_fingerprint(&expected_layout);
    assert_ne!(swapped_fingerprint, expected_fingerprint);
    let wrong_fingerprint = expected_fingerprint ^ 1;
    assert_ne!(wrong_fingerprint, swapped_fingerprint);

    let rows = registration_rows(&session.app.world);
    run_quarantine_control(
        &mut session.app.world,
        entity,
        type_id,
        &rows,
        "wrong-layout-fingerprint",
        wrong_fingerprint,
        expected_fingerprint,
    );
    run_quarantine_control(
        &mut session.app.world,
        entity,
        type_id,
        &rows,
        "swapped-field-identities",
        swapped_fingerprint,
        expected_fingerprint,
    );
    let runtime_config = scripts_dir.path().join("ScriptTestAssembly.runtimeconfig.json");
    let host = crate::shared_coreclr_host(&runtime_config, ManagedHostKind::Editor)
        .expect("reuse CoreCLR host for missing-export control");
    run_missing_export_control(&mut session.app.world, entity, type_id, host, &missing_export_dll);

    assert_eq!(
        crate::teardown_managed_play(&mut session.app.world).expect("teardown managed play"),
        1
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn decode_managed_field_observation(path: &Path) -> (i32, u32, String) {
    let bytes = std::fs::read(path).expect("read FieldBoundaryProbe observation");
    assert!(bytes.len() >= 16, "managed field observation is truncated");
    assert_eq!(
        u32::from_le_bytes(bytes[0..4].try_into().expect("field evidence magic")),
        FIELD_EVIDENCE_MAGIC
    );
    let health = i32::from_le_bytes(bytes[4..8].try_into().expect("managed Health bytes"));
    let speed_bits = u32::from_le_bytes(bytes[8..12].try_into().expect("managed Speed bytes"));
    let label_len = i32::from_le_bytes(bytes[12..16].try_into().expect("managed Label length"));
    let label_len = usize::try_from(label_len).expect("non-negative Label length");
    assert_eq!(bytes.len(), 16 + label_len);
    let label = String::from_utf8(bytes[16..].to_vec()).expect("managed Label observation must be UTF-8");
    (health, speed_bits, label)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_native_storage(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
    layout: &FieldBlobEntry,
) -> (i32, u32, String) {
    let store = world.resource::<ManagedScriptStore>();
    let entry = store.get(entity, type_id).expect("attached FieldBoundaryProbe storage");
    let fixed = entry.fixed_fields();
    assert_eq!(fixed.len(), 8);
    let health = i32_at(fixed, field_offset(layout, "Health"));
    let speed_bits = u32::from_le_bytes(
        fixed[field_offset(layout, "Speed")..field_offset(layout, "Speed") + 4]
            .try_into()
            .expect("native Speed bytes"),
    );
    let label_bytes = &store
        .dynamic_fields(entity)
        .and_then(|fields| fields.get(type_id.value(), "Label"))
        .expect("native Label dynamic storage")
        .bytes;
    assert!(label_bytes.len() >= 4);
    let length = i32::from_le_bytes(label_bytes[0..4].try_into().expect("Label length prefix"));
    let length = usize::try_from(length).expect("non-negative Label length");
    assert_eq!(label_bytes.len(), 4 + length);
    let label = String::from_utf8(label_bytes[4..].to_vec()).expect("native Label must be UTF-8");
    (health, speed_bits, label)
}

#[cfg(not(target_arch = "wasm32"))]
fn swapped_field_fingerprint(entry: &FieldBlobEntry) -> u64 {
    let mut swapped = entry.clone();
    swapped.layout_fingerprint = 0;
    for field in &mut swapped.fields {
        field.ecs_offset = if field.ecs_offset == 0 { 4 } else { 0 };
    }
    canonical_script_layout_fingerprint(&swapped).expect("compute swapped layout fingerprint")
}

#[cfg(not(target_arch = "wasm32"))]
fn run_quarantine_control(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
    rows: &[RegistrationRow],
    control_id: &str,
    replacement_fingerprint: u64,
    expected_fingerprint: u64,
) {
    let before = project_native_state(world, entity, type_id, Some(SCRIPT_NAME));
    acacia_script_cs::ffi::world_ptr::enter_world(world, |_| {
        acacia_script_cs::acacia_error_clear();
        assert_eq!(
            acacia_script_cs::ffi::script::acacia_script_registration_begin(),
            StatusCode::Ok
        );
        for row in rows {
            stage_registration(
                row,
                if row.name == SCRIPT_NAME {
                    replacement_fingerprint
                } else {
                    row.layout_fingerprint
                },
            );
        }
        assert_eq!(
            acacia_script_cs::ffi::script::acacia_script_registration_commit(),
            StatusCode::Ok
        );
        assert_eq!(
            public_last_error_length(),
            1,
            "{control_id} must leave last error empty when quarantining"
        );
    })
    .expect("enter world for quarantine control");

    {
        let quarantine = world.resource::<ScriptQuarantine>();
        assert_eq!(
            quarantine.iter().map(|(name, _)| name).collect::<Vec<_>>(),
            [SCRIPT_NAME],
            "{control_id} must quarantine only {SCRIPT_NAME}"
        );
        let reason = quarantine.reason(SCRIPT_NAME).expect("quarantine reason");
        assert!(reason.contains(SCRIPT_NAME), "{reason}");
        assert!(reason.contains("uses layout fingerprint"), "{reason}");
        assert!(reason.contains(&format!("{replacement_fingerprint:#018x}")), "{reason}");
        assert!(reason.contains(&format!("{expected_fingerprint:#018x}")), "{reason}");

        let script_types = world.resource::<ScriptTypeMap>();
        assert!(script_types.active_info(type_id).is_none());
        assert!(!script_types.registration_set_active());
        assert!(!world.resource::<ManagedLifecycleRegistry>().registration_set_active());
        assert_eq!(
            registration_rows(world)
                .into_iter()
                .map(|row| row.name)
                .collect::<Vec<_>>(),
            rows.iter()
                .filter(|row| row.name != SCRIPT_NAME)
                .map(|row| row.name.clone())
                .collect::<Vec<_>>()
        );
    }

    let after = project_native_state(world, entity, type_id, Some(SCRIPT_NAME));
    assert_eq!(
        before, after,
        "{control_id} changed managed native state quarantine must preserve"
    );

    let status = acacia_script_cs::ffi::world_ptr::enter_world(world, |_| {
        assert_eq!(
            acacia_script_cs::ffi::script::acacia_script_registration_begin(),
            StatusCode::Ok
        );
        for row in rows {
            stage_registration(row, row.layout_fingerprint);
        }
        acacia_script_cs::ffi::script::acacia_script_registration_commit()
    })
    .expect("enter world for repair");
    assert_eq!(status, StatusCode::Ok, "{}", read_public_last_error());
    assert!(
        world
            .get_resource::<ScriptQuarantine>()
            .is_none_or(|quarantine| quarantine.is_empty()),
        "repaired registration set must clear quarantine"
    );
    assert!(
        world.resource::<ScriptTypeMap>().active_info(type_id).is_some(),
        "repaired registration set must re-register {SCRIPT_NAME}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn run_missing_export_control(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
    host: &acacia_script_cs::hosting::bridge::CoreClrHost,
    missing_export_dll: &Path,
) {
    let before = project_native_state(world, entity, type_id, None);
    let err = acacia_script_cs::ffi::world_ptr::enter_world(world, |_| {
        host.initialize_project_assembly(missing_export_dll)
            .expect_err("missing required managed bootstrap export must fail")
    })
    .expect("enter world for missing-export control");
    match err {
        ScriptingError::FunctionNotFound { type_name, method_name } => {
            assert!(
                type_name.contains("Acacia.Engine.GeneratedRuntimeBootstrap"),
                "{type_name}"
            );
            assert!(method_name.contains("InitializeForAcaciaHost"), "{method_name}");
        }
        other => panic!("missing required managed export returned {other:?}"),
    }
    let after = project_native_state(world, entity, type_id, None);
    assert_eq!(before, after, "missing required export mutated managed native state");
}

#[cfg(not(target_arch = "wasm32"))]
fn build_missing_bootstrap_export(project_dir: &Path) -> PathBuf {
    // Not canonicalized: on Windows that gives a `\\?\` path, which the C# compiler refuses.
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the crate is two folders below the workspace root");
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .expect("prepare pinned .NET SDK for missing-bootstrap fixture");
    std::fs::create_dir_all(project_dir).expect("create missing-bootstrap source directory");
    let csproj_path = project_dir.join("MissingBootstrapExport.csproj");
    std::fs::write(
        &csproj_path,
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n\
         \x20 <PropertyGroup>\n\
         \x20   <TargetFramework>net10.0</TargetFramework>\n\
         \x20   <AllowUnsafeBlocks>true</AllowUnsafeBlocks>\n\
         \x20   <Nullable>enable</Nullable>\n\
         \x20   <ImplicitUsings>enable</ImplicitUsings>\n\
         \x20   <GenerateRuntimeConfigurationFiles>true</GenerateRuntimeConfigurationFiles>\n\
         \x20 </PropertyGroup>\n\
         \x20 <ItemGroup>\n\
         \x20   <Compile Include=\"$(AcaciaRepositoryRoot)/dotnet/Acacia/Engine/CompilerServices/ManagedAbi.cs\" \
         Link=\"ManagedAbi.cs\" />\n\
         \x20   <Compile Include=\"$(AcaciaRepositoryRoot)/dotnet/Acacia/Analyzers/Markers/*.cs\" />\n\
         \x20 </ItemGroup>\n\
         </Project>\n",
    )
    .expect("write MissingBootstrapExport.csproj");
    std::fs::write(
        project_dir.join("MissingManagedBootstrap.cs"),
        "using System.Runtime.InteropServices;\n\
         using Acacia.Engine.CompilerServices;\n\n\
         namespace Acacia.Engine;\n\n\
         public static class GeneratedRuntimeBootstrap\n\
         {\n\
         \x20   [UnmanagedCallersOnly]\n\
         \x20   public static int NativeVersion() => ManagedAbi.Version | ManagedAbi.EditorCapability;\n\
         }\n",
    )
    .expect("write MissingManagedBootstrap.cs");
    let output = dotnet
        .command_in(project_dir)
        .arg("build")
        .arg(&csproj_path)
        .args([
            "-c".to_owned(),
            "Release".to_owned(),
            format!("-p:AcaciaRepositoryRoot={}", repo_root.display()),
        ])
        .output()
        .expect("build MissingBootstrapExport fixture");
    assert!(
        output.status.success(),
        "MissingBootstrapExport build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let dll = project_dir.join("bin/Release/net10.0/MissingBootstrapExport.dll");
    assert!(dll.is_file(), "missing built fixture at {}", dll.display());
    dll
}

#[cfg(not(target_arch = "wasm32"))]
fn registration_rows(world: &acacia_ecs::World) -> Vec<RegistrationRow> {
    let script_types = world.resource::<ScriptTypeMap>();
    let lifecycle = world.resource::<ManagedLifecycleRegistry>();
    script_types
        .iter_script_types()
        .map(|type_id| {
            let info = script_types
                .active_info(*type_id)
                .expect("registration-order type must be active");
            RegistrationRow {
                type_id: type_id.value(),
                name: info.name.clone(),
                layout_fingerprint: info.layout_fingerprint,
                callback_mask: info.callback_mask.0,
                execution_order: info.execution_order,
                required_components: info.required_components.iter().map(|req| req.value()).collect(),
                lifecycle: CALLBACK_BITS
                    .into_iter()
                    .filter_map(|callback_bit| {
                        lifecycle
                            .descriptor(*type_id, callback_bit)
                            .map(|descriptor| LifecycleRow {
                                callback_bit,
                                access_mode: descriptor.access_mode() as u8,
                                reads: descriptor.reads().iter().map(|k| [k.domain(), k.value()]).collect(),
                                writes: descriptor.writes().iter().map(|k| [k.domain(), k.value()]).collect(),
                            })
                    })
                    .collect(),
            }
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn stage_registration(row: &RegistrationRow, fingerprint: u64) {
    let name_len = i32::try_from(row.name.len()).expect("script name fits i32");
    // SAFETY: `row.name` lives for the call and its exact UTF-8 byte length is passed as `name_len`.
    let status = unsafe {
        acacia_script_cs::ffi::script::acacia_script_register_type(
            FfiScriptTypeId(row.type_id),
            fingerprint,
            row.name.as_ptr(),
            name_len,
            row.callback_mask,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        acacia_script_cs::ffi::script::acacia_script_set_execution_order(
            FfiScriptTypeId(row.type_id),
            row.execution_order,
        ),
        StatusCode::Ok
    );
    let required_ptr = if row.required_components.is_empty() {
        ptr::null()
    } else {
        row.required_components.as_ptr()
    };
    assert_eq!(
        // SAFETY: `required_ptr` is null iff count is 0; otherwise it points into the live slice.
        unsafe {
            acacia_script_cs::ffi::script::acacia_script_set_required_components(
                FfiScriptTypeId(row.type_id),
                required_ptr,
                i32::try_from(row.required_components.len()).expect("required count fits i32"),
            )
        },
        StatusCode::Ok
    );
    for desc in &row.lifecycle {
        let reads: Vec<u64> = desc.reads.iter().flatten().copied().collect();
        let writes: Vec<u64> = desc.writes.iter().flatten().copied().collect();
        let reads_ptr = if reads.is_empty() { ptr::null() } else { reads.as_ptr() };
        let writes_ptr = if writes.is_empty() {
            ptr::null()
        } else {
            writes.as_ptr()
        };
        assert_eq!(
            // SAFETY: Each flat slice has 2 u64 values per entry and outlives the call; null iff empty.
            unsafe {
                acacia_script_cs::ffi::script::acacia_script_set_lifecycle_descriptor(
                    FfiScriptTypeId(row.type_id),
                    desc.callback_bit,
                    desc.access_mode,
                    reads_ptr,
                    i32::try_from(desc.reads.len()).expect("reads count fits i32"),
                    writes_ptr,
                    i32::try_from(desc.writes.len()).expect("writes count fits i32"),
                )
            },
            StatusCode::Ok
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn project_native_state(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    target_type: ScriptTypeId,
    refused: Option<&str>,
) -> NativeStateProjection {
    let pending = world.get_component::<PendingScriptFields>(entity).map(|pending| {
        let mut fields = pending
            .scripts
            .iter()
            .map(|(name, bytes)| {
                (
                    name.clone(),
                    bytes.clone(),
                    pending.is_enabled(name).expect("pending field has enabled state"),
                )
            })
            .collect::<Vec<_>>();
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        fields
    });
    let store = world.resource::<ManagedScriptStore>();
    let store_revisions = store.revisions();
    let mut store_entries = store
        .iter()
        .map(|(entry_entity, script_type, entry)| {
            let mut dynamic = store
                .dynamic_fields(entry_entity)
                .into_iter()
                .flat_map(|fields| fields.iter_script(script_type.value()))
                .map(|(name, value)| {
                    (
                        name.to_owned(),
                        value.encoding as u8,
                        value.bytes.clone(),
                        value.version,
                    )
                })
                .collect::<Vec<_>>();
            dynamic.sort_by(|a, b| a.0.cmp(&b.0));
            StoreEntryProjection {
                entity_index: entry_entity.index(),
                entity_generation: entry_entity.generation(),
                script_type_id: script_type.value(),
                gc_handle: entry.slot().gc_handle,
                callback_mask: entry.slot().callback_mask,
                enabled: acacia_scripting_core::managed_component::is_enabled(world, entry_entity, script_type),
                started: entry.slot().started,
                lifecycle_active: entry.is_lifecycle_active(),
                attachment_identity: entry.attachment_identity(),
                insertion_sequence: entry.insertion_sequence(),
                fixed_fields: entry.fixed_fields().to_vec(),
                dynamic,
            }
        })
        .collect::<Vec<_>>();
    store_entries.sort_by_key(|e| (e.entity_index, e.entity_generation, e.script_type_id));

    let mut script_rows = registration_rows(world);
    script_rows.retain(|row| Some(row.name.as_str()) != refused);
    script_rows.sort_by_key(|row| row.type_id);

    let script_types = world.resource::<ScriptTypeMap>();
    let lifecycle = world.resource::<ManagedLifecycleRegistry>();
    let field_map = world.resource::<FieldMapResource>();
    let mut field_map_rows = field_map
        .named_script_types()
        .map(|(name, entry)| (name.to_owned(), entry.type_id, entry.layout_fingerprint))
        .collect::<Vec<_>>();
    field_map_rows.sort();
    let target = field_map.get_by_id(target_type.value()).expect("target field metadata");
    let mut reference_names = world
        .resource::<ScriptReferenceFieldRegistry>()
        .script_names()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    reference_names.sort();

    NativeStateProjection {
        managed_play_loaded: crate::managed_play_is_loaded(world),
        entity_alive: world.is_alive(entity),
        pending,
        store_instance: store_revisions.instance(),
        store_topology_revision: store_revisions.topology(),
        store_dispatch_revision: store_revisions.dispatch_state(),
        store_entries,
        registry_revisions: refused.is_none().then(|| {
            (
                script_types.active_revision(),
                script_types.dispatch_revision(),
                lifecycle.revision(),
            )
        }),
        script_registration_staged: script_types.registration_set_active(),
        script_rows,
        lifecycle_registration_staged: lifecycle.registration_set_active(),
        field_map_instance: field_map.instance_id(),
        field_map_rows,
        target_fixed: target
            .fields
            .iter()
            .map(|f| (f.name.clone(), f.type_tag, f.ecs_offset, f.replication.wire_bits()))
            .collect(),
        target_dynamic: target
            .dynamic_fields
            .iter()
            .map(|f| {
                (
                    f.name.clone(),
                    f.kind as u8,
                    f.element_tag,
                    f.key_tag,
                    f.value_tag,
                    f.replication.wire_bits(),
                )
            })
            .collect(),
        component_count: world
            .resource::<acacia_node::NodeComponentRegistry>()
            .descriptors()
            .count(),
        reference_names,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn public_last_error_length() -> i32 {
    // SAFETY: Null `buf` queries the required buffer size without writing.
    unsafe { acacia_script_cs::acacia_error_get_last(ptr::null_mut(), 0) }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_public_last_error() -> String {
    let required = public_last_error_length();
    assert!(required > 1, "failed registration must publish a diagnostic");
    let mut bytes = vec![0_u8; required as usize];
    // SAFETY: `bytes` owns `required` writable bytes matching `buf_len`.
    let written = unsafe {
        acacia_script_cs::acacia_error_get_last(
            bytes.as_mut_ptr(),
            i32::try_from(bytes.len()).expect("error buffer length"),
        )
    };
    assert_eq!(written, required);
    assert_eq!(bytes.pop(), Some(0));
    String::from_utf8(bytes).expect("registration error must be UTF-8")
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, Eq, PartialEq)]
struct RegistrationRow {
    type_id: u64,
    name: String,
    layout_fingerprint: u64,
    callback_mask: u32,
    execution_order: i32,
    required_components: Vec<u64>,
    lifecycle: Vec<LifecycleRow>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, Eq, PartialEq)]
struct LifecycleRow {
    callback_bit: u32,
    access_mode: u8,
    reads: Vec<[u64; 2]>,
    writes: Vec<[u64; 2]>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Eq, PartialEq)]
struct NativeStateProjection {
    managed_play_loaded: bool,
    entity_alive: bool,
    pending: Option<Vec<(String, Vec<u8>, bool)>>,
    store_instance: u64,
    store_topology_revision: u64,
    store_dispatch_revision: u64,
    store_entries: Vec<StoreEntryProjection>,
    registry_revisions: Option<(u64, u64, u64)>,
    script_registration_staged: bool,
    script_rows: Vec<RegistrationRow>,
    lifecycle_registration_staged: bool,
    field_map_instance: u64,
    field_map_rows: Vec<(String, u64, u64)>,
    target_fixed: Vec<(String, u8, u16, u8)>,
    target_dynamic: Vec<(String, u8, u8, u8, u8, u8)>,
    component_count: usize,
    reference_names: Vec<String>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Eq, PartialEq)]
struct StoreEntryProjection {
    entity_index: u32,
    entity_generation: u32,
    script_type_id: u64,
    gc_handle: u64,
    callback_mask: u32,
    enabled: bool,
    started: u8,
    lifecycle_active: bool,
    attachment_identity: u64,
    insertion_sequence: u64,
    fixed_fields: Vec<u8>,
    dynamic: Vec<(String, u8, Vec<u8>, u64)>,
}
