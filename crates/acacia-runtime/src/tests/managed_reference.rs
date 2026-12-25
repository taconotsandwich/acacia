use super::*;

#[cfg(not(target_arch = "wasm32"))]
const MANAGED_REFERENCE_PROBE_RELOAD: u8 = 1;
#[cfg(not(target_arch = "wasm32"))]
const MANAGED_REFERENCE_PROBE_TEARDOWN: u8 = 2;

#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_COLLECTION_FORWARD: std::sync::Mutex<
    Option<acacia_scripting_core::dispatch::ManagedScriptDispatchPacketFn>,
> = std::sync::Mutex::new(None);
#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_COLLECTION_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_COLLECTION_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_COLLECTION_ENTRIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_COLLECTION_INVARIANT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

#[cfg(not(target_arch = "wasm32"))]
unsafe extern "C" fn observe_managed_reference_collection(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    use acacia_scripting_core::script_packet::{
        DispatchControlRecord, Opcode, PacketView, RetirementIdentity, ScriptDispatchControl,
    };

    // SAFETY: This probe is installed as `ScriptDispatcher::dispatch_packet`, and every host path
    // that calls it (`managed_dispatch::invoke`, `ManagedPhasePacket`, `ManagedControlPacket`)
    // passes its own packet `Vec` and full length, borrowed exclusively for the call: `packet_len`
    // initialized, writable bytes, as `ManagedScriptDispatchPacketFn` documents.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let observed = (|| {
        let view = PacketView::decode_request(packet).map_err(|error| error.to_string())?;
        let header = view.header();
        if header.opcode != Opcode::DispatchControl {
            return Ok(());
        }
        let controls = view
            .records::<DispatchControlRecord>(
                header.records_offset,
                header.record_count,
                "managed reference probe controls",
            )
            .map_err(|error| error.to_string())?;
        for control in controls {
            if control.control != ScriptDispatchControl::RetireReferences {
                continue;
            }
            let entries = view
                .records::<RetirementIdentity>(
                    control.entries_offset,
                    control.entry_count,
                    "managed reference probe retirements",
                )
                .map_err(|error| error.to_string())?;
            observe_managed_reference_retirements(control.context_entity_bits, &entries);
        }
        Ok::<(), String>(())
    })();
    if observed.is_err() {
        MANAGED_REFERENCE_COLLECTION_INVARIANT.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    let forward = *MANAGED_REFERENCE_COLLECTION_FORWARD
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let forward = forward.expect("managed dispatch callback must be installed");
    // SAFETY: `forward` is the managed `DispatchPacket` callback this probe replaced, taken from
    // the world's `ScriptDispatcher` and resolved from the shared, never-unloaded runtime. It
    // receives the same packet pointer and full capacity this probe got, and the `packet` slice
    // above is no longer used, so the managed side has the buffer to itself.
    unsafe { forward(packet_ptr, packet_len) }
}

#[cfg(not(target_arch = "wasm32"))]
fn observe_managed_reference_retirements(
    entity_bits: u64,
    entries: &[acacia_scripting_core::script_packet::RetirementIdentity],
) {
    use std::sync::atomic::Ordering;

    let entity = acacia_scripting_core::FfiEntity(entity_bits);
    MANAGED_REFERENCE_COLLECTION_CALLS.fetch_add(1, Ordering::SeqCst);
    MANAGED_REFERENCE_COLLECTION_ENTRIES.fetch_add(entries.len(), Ordering::SeqCst);

    let mode = MANAGED_REFERENCE_COLLECTION_MODE.load(Ordering::SeqCst);
    let valid = acacia_script_cs::ffi::access::read_world(|world| {
        let entity = acacia_core::Entity::from(entity);
        match mode {
            MANAGED_REFERENCE_PROBE_RELOAD => {
                let Some(table) = world.get_component::<acacia_script_fields::ScriptReferenceTable>(entity) else {
                    return false;
                };
                entries.iter().all(|retired| {
                    let expected_target: u64 = match retired.reference_id {
                        1 => 2,
                        2 => 1,
                        _ => return false,
                    };
                    let Ok(reference_id) = acacia_script_fields::ReferenceId::new(retired.reference_id) else {
                        return false;
                    };
                    let Some(entry) = table.get(reference_id) else {
                        return false;
                    };
                    table.owner().value() == retired.table_owner_id
                        && entry.concrete_type_id() == retired.concrete_type_id
                        && entry.layout_id().value() == retired.layout_id
                        && entry.gc_handle().0 == 0
                        && entry.links().len() == 2
                        && entry
                            .links()
                            .iter()
                            .all(|link| link.target().value() == expected_target)
                })
            }
            MANAGED_REFERENCE_PROBE_TEARDOWN => world
                .get_component::<acacia_script_fields::ScriptReferenceTable>(entity)
                .is_none(),
            _ => true,
        }
    })
    .unwrap_or(false);
    if !valid {
        MANAGED_REFERENCE_COLLECTION_INVARIANT.store(false, Ordering::SeqCst);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn install_managed_reference_collection_probe(world: &mut acacia_ecs::World, mode: u8) {
    use std::sync::atomic::Ordering;

    let callback = world
        .resource::<acacia_scripting_core::dispatch::ScriptDispatcher>()
        .dispatch_packet
        .expect("managed dispatch callback must be installed");
    *MANAGED_REFERENCE_COLLECTION_FORWARD
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(callback);
    MANAGED_REFERENCE_COLLECTION_MODE.store(mode, Ordering::SeqCst);
    MANAGED_REFERENCE_COLLECTION_CALLS.store(0, Ordering::SeqCst);
    MANAGED_REFERENCE_COLLECTION_ENTRIES.store(0, Ordering::SeqCst);
    MANAGED_REFERENCE_COLLECTION_INVARIANT.store(true, Ordering::SeqCst);
    world
        .resource_mut::<acacia_scripting_core::dispatch::ScriptDispatcher>()
        .dispatch_packet = Some(observe_managed_reference_collection);
}

#[cfg(not(target_arch = "wasm32"))]
fn find_generated_source(root: &std::path::Path, file_name: &str) -> Option<std::path::PathBuf> {
    for entry in std::fs::read_dir(root).ok()? {
        let entry = entry.ok()?;
        let path = entry.path();
        if entry.file_type().ok()?.is_dir() {
            if let Some(found) = find_generated_source(&path, file_name) {
                return Some(found);
            }
        } else if path.file_name().and_then(|name| name.to_str()) == Some(file_name) {
            return Some(path);
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct ManagedReferenceScripts(std::path::PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl ManagedReferenceScripts {
    pub(super) fn path(&self) -> &std::path::Path {
        &self.0
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct FileLockGuard(std::path::PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl Drop for FileLockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn acquire_managed_reference_lock(lock_path: &std::path::Path) -> FileLockGuard {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        match std::fs::OpenOptions::new().write(true).create_new(true).open(lock_path) {
            Ok(_) => return FileLockGuard(lock_path.to_path_buf()),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if std::time::Instant::now() >= deadline {
                    panic!(
                        "timed out waiting for managed reference fixture lock at {}",
                        lock_path.display()
                    );
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(error) => panic!("create managed reference fixture lock {}: {error}", lock_path.display()),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
static MANAGED_REFERENCE_SCRIPTS: std::sync::OnceLock<ManagedReferenceScripts> = std::sync::OnceLock::new();

#[cfg(not(target_arch = "wasm32"))]
fn build_managed_reference_scripts() -> &'static ManagedReferenceScripts {
    MANAGED_REFERENCE_SCRIPTS.get_or_init(|| stage_test_assembly(None))
}

/// Build `ScriptTestAssembly` and stage it with its metadata, whole or as
/// `edit` leaves it: the constant the assembly's project compiles it with.
#[cfg(not(target_arch = "wasm32"))]
fn stage_test_assembly(edit: Option<&str>) -> ManagedReferenceScripts {
    let fixture_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-script-cs/tests/fixtures/ScriptTestAssembly");
    let dotnet_artifacts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/dotnet");
    let fixture_obj = dotnet_artifacts
        .join("obj/ScriptTestAssembly")
        .join(edit.unwrap_or_default());
    std::fs::create_dir_all(&fixture_obj).unwrap();
    let _lock = acquire_managed_reference_lock(&dotnet_artifacts.join("managed-reference-scripts.lock"));
    let assembly_list = fixture_obj.join("acacia-runtime-test-metadata-assemblies.txt");
    let _ = std::fs::remove_file(&assembly_list);
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .expect("prepare pinned .NET SDK for managed reference fixture");
    let build = dotnet
        .command_in(&fixture_dir)
        .arg("build")
        .arg("-c")
        .arg("Release")
        .arg("-p:AcaciaEditor=true")
        .arg("-p:GenerateRuntimeConfigurationFiles=true")
        .arg(format!("-p:ScriptEdit={}", edit.unwrap_or_default()))
        .arg(format!("-p:AcaciaMetadataAssemblyList={}", assembly_list.display()))
        .output()
        .expect("build ScriptTestAssembly fixture");
    assert!(
        build.status.success(),
        "ScriptTestAssembly build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let mut metadata_assemblies = std::fs::read_to_string(&assembly_list)
        .expect("entry build must emit its metadata assembly list")
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(std::path::PathBuf::from)
        .collect::<Vec<_>>();
    metadata_assemblies.sort();
    metadata_assemblies.dedup();
    let mut metadata_names = metadata_assemblies
        .iter()
        .map(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .expect("metadata assembly filename")
                .to_owned()
        })
        .collect::<Vec<_>>();
    metadata_names.sort();
    assert_eq!(
        metadata_names,
        [
            "Acacia.Engine.dll",
            "ScriptPackageAssembly.dll",
            "ScriptTestAssembly.dll"
        ]
    );
    let bootstrap_path = find_generated_source(&fixture_obj.join("generated"), "GeneratedRuntimeBootstrap.g.cs")
        .expect("entry build must emit GeneratedRuntimeBootstrap source");
    let bootstrap = std::fs::read_to_string(bootstrap_path).expect("read generated entry runtime bootstrap");
    assert!(bootstrap.contains("global::Acacia.Generated.Modules.ScriptPackageAssembly_"));
    assert!(bootstrap.contains(".AcaciaGeneratedModule.RegisterScriptsForNativeHost();"));

    // CoreCLR pins the first Acacia.Engine.dll path for the lifetime of the test process, so
    // stage once under target/dotnet (cleaned by cargo clean) rather than leaving a kept
    // TempDir in /tmp.
    let scripts_dir = match edit {
        None => dotnet_artifacts.join("managed-reference-scripts"),
        Some(edit) => dotnet_artifacts.join("managed-reference-scripts-edited").join(edit),
    };
    let fixture_bin = dotnet_artifacts
        .join("bin/ScriptTestAssembly")
        .join(edit.unwrap_or("Release"))
        .join("net10.0");
    let built_assembly = fixture_bin.join("ScriptTestAssembly.dll");
    let staged_assembly = scripts_dir.join("ScriptTestAssembly.dll");
    let staged_manifest = scripts_dir.join("descriptor_manifest.json");
    let up_to_date = staged_manifest.is_file()
        && staged_assembly.is_file()
        && built_assembly
            .metadata()
            .and_then(|src| src.modified())
            .ok()
            .zip(staged_assembly.metadata().and_then(|dst| dst.modified()).ok())
            .is_some_and(|(src, dst)| dst >= src);
    if !up_to_date {
        if scripts_dir.exists() {
            std::fs::remove_dir_all(&scripts_dir).expect("clear prior managed scripts fixture directory");
        }
        std::fs::create_dir_all(&scripts_dir).expect("create managed scripts fixture directory");
        dotnet
            .write_hostfxr_marker(&fixture_bin.join("ScriptTestAssembly.runtimeconfig.json"))
            .expect("record pinned hostfxr for managed reference fixture");
        for entry in std::fs::read_dir(&fixture_bin).expect("read ScriptTestAssembly output") {
            let entry = entry.expect("read ScriptTestAssembly output entry");
            if entry.file_type().expect("read fixture output type").is_file() {
                std::fs::copy(entry.path(), scripts_dir.join(entry.file_name()))
                    .expect("copy ScriptTestAssembly output");
            }
        }

        let package_config =
            dotnet_artifacts.join("bin/ScriptPackageAssembly/Release/net10.0/ScriptPackageAssembly.runtimeconfig.json");
        std::fs::copy(
            package_config,
            scripts_dir.join("ScriptPackageAssembly.runtimeconfig.json"),
        )
        .expect("stage the referenced configuration to exercise entry selection");
        acacia_scripting_build::retain_coreclr_runtime_config(&scripts_dir, Some("ScriptTestAssembly"))
            .expect("stage only the resolved entry configuration");

        let weaver =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dotnet/Acacia/Weaver/Acacia.Weaver.csproj");
        let mut metadata_command = dotnet.command_in(&fixture_dir);
        metadata_command
            .arg("run")
            .arg("-c")
            .arg("Release")
            .arg("--project")
            .arg(weaver)
            .arg("--")
            .arg("--metadata");
        for assembly in &metadata_assemblies {
            metadata_command
                .arg("--assembly")
                .arg(scripts_dir.join(assembly.file_name().expect("metadata assembly filename")));
        }
        let metadata = metadata_command
            .arg("--rust-output-dir")
            .arg(scripts_dir.join("rust"))
            .arg("--binary-output-dir")
            .arg(&scripts_dir)
            .output()
            .expect("extract metadata from the exact woven ScriptTestAssembly fixture");
        assert!(
            metadata.status.success(),
            "ScriptTestAssembly metadata extraction failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&metadata.stdout),
            String::from_utf8_lossy(&metadata.stderr)
        );
    }
    assert!(scripts_dir.join("rust/script_fields.rs").is_file());
    assert!(scripts_dir.join("field_map.bin").is_file());
    assert!(scripts_dir.join("behavior_manifest.json").is_file());
    assert!(scripts_dir.join("data_manifest.json").is_file());
    assert!(scripts_dir.join("descriptor_manifest.json").is_file());
    ManagedReferenceScripts(scripts_dir)
}

mod metadata;
#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
mod native_plugin_import;
mod state;
