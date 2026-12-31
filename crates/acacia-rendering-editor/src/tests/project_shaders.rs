use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use acacia_asset::{
    AssetKey, CompiledShaderLibrary, ImportActionIdentity, ImportAssetDependency, ImportPrimaryInput, ImportRecord,
    ImportTarget, ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput, ProjectImportStore,
    hash_bytes,
};
use acacia_core::{Asset, AssetId, AssetState};
use acacia_ecs::{Resource, World};
use acacia_gpu::{PipelineCache, ShaderArtifactPackage, ShaderEntryPoint, ShaderModuleStore};
use acacia_loader::{AssetServer, Bytes, BytesLoader, Handle};
use acacia_node::ScenePreparers;
use acacia_rhi::{ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage};
use acacia_shader::{EMPTY_SHADER_LIBRARY, ShaderLibrary, ShaderVariantCache, VariantKey};
#[cfg(feature = "host")]
use acacia_shader::{Shader, ShaderLoader};

use super::sync_world_shaders;

#[derive(Default)]
struct PrepareCounter(usize);

impl Resource for PrepareCounter {}

fn count_prepare(world: &mut World) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    world.resource_mut::<PrepareCounter>().0 += 1;
    Ok(())
}

fn fail_prepare(_world: &mut World) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    Err("preparer failed".into())
}

fn synthetic_package(tag: u8) -> ShaderArtifactPackage {
    let descriptor = ShaderDescriptor {
        label: None,
        package_digest: [tag.wrapping_add(1); 32],
        artifact_digest: [tag.wrapping_add(2); 32],
        interface_digest: [tag; 32],
        artifact: ShaderArtifact {
            backend: BackendId::WGPU,
            format: ArtifactFormatId::WGPU_WGSL,
            payload: vec![tag; 8].into(),
            backend_abi: Vec::new().into(),
        },
    };
    ShaderArtifactPackage::new(
        vec![descriptor],
        vec![ShaderEntryPoint {
            stage: ShaderStage::Vertex,
            name: "vs_main".to_string(),
            id: ShaderEntryPointId::new(1, 1).expect("non-zero entry point ID"),
        }],
        Vec::new(),
    )
    .expect("valid synthetic shader package")
}

fn push_str32(buf: &mut Vec<u8>, value: &str) {
    buf.extend_from_slice(&u32::try_from(value.len()).unwrap().to_le_bytes());
    buf.extend_from_slice(value.as_bytes());
}

fn encode_single_variant_acsl(key: &VariantKey, package: &ShaderArtifactPackage) -> Vec<u8> {
    let descriptor = &package.artifacts()[0];
    let entry = &package.entries()[0];

    let mut body = Vec::new();
    // 2 blobs: payload (0), empty backend_abi (1); 1 variant.
    body.extend_from_slice(&2u32.to_le_bytes());
    body.extend_from_slice(&1u32.to_le_bytes());
    body.extend_from_slice(&(descriptor.artifact.payload.len() as u64).to_le_bytes());
    body.extend_from_slice(&descriptor.artifact.payload);
    body.extend_from_slice(&(descriptor.artifact.backend_abi.len() as u64).to_le_bytes());
    body.extend_from_slice(&descriptor.artifact.backend_abi);

    push_str32(&mut body, &key.shader);
    body.extend_from_slice(&u32::try_from(key.defines.len()).unwrap().to_le_bytes());
    for define in &key.defines {
        push_str32(&mut body, define);
    }

    body.extend_from_slice(&1u32.to_le_bytes());
    body.push(0); // label = None
    body.extend_from_slice(&descriptor.artifact.backend.value().to_le_bytes());
    body.extend_from_slice(&descriptor.artifact.format.value().to_le_bytes());
    body.extend_from_slice(&descriptor.package_digest);
    body.extend_from_slice(&descriptor.artifact_digest);
    body.extend_from_slice(&descriptor.interface_digest);
    body.extend_from_slice(&0u32.to_le_bytes()); // payload blob index
    body.extend_from_slice(&1u32.to_le_bytes()); // backend_abi blob index

    body.extend_from_slice(&1u32.to_le_bytes());
    body.push(1); // ShaderStage::Vertex
    body.extend_from_slice(&[0; 3]);
    body.extend_from_slice(&entry.id.namespace().to_le_bytes());
    body.extend_from_slice(&entry.id.local().to_le_bytes());
    push_str32(&mut body, &entry.name);

    body.extend_from_slice(&0u32.to_le_bytes()); // 0 overrides

    let mut out = Vec::with_capacity(17 + body.len());
    out.extend_from_slice(b"ACSL");
    out.extend_from_slice(&0u32.to_le_bytes()); // version 0
    out.push(0); // STORED
    out.extend_from_slice(&(body.len() as u64).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

fn write_shader_library_bytes(project_root: &Path, target: &ImportTarget, bytes: Option<&[u8]>) {
    let mut write = ProjectImportStore::begin_write(project_root).unwrap();
    let library_meta = if let Some(bytes) = bytes {
        let savepoint = write.begin_savepoint().unwrap();
        let staged = savepoint.output_dir().join("shaders.acsl");
        std::fs::write(&staged, bytes).unwrap();
        let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
        let digest = prepared.outputs().next().unwrap().object_sha256().clone();
        write.publish_savepoint(prepared).unwrap();
        Some(CompiledShaderLibrary {
            object_sha256: digest,
            backends: vec!["wgpu".to_string()],
            compilation_stamp: acacia_asset::hash_bytes(bytes),
        })
    } else {
        None
    };
    write
        .manifest_mut(target)
        .set_compiled_outputs(Vec::new(), library_meta)
        .unwrap();
    write.commit().unwrap();
}

#[test]
fn sync_world_shaders_is_noop_without_variant_cache() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    write_shader_library_bytes(project.path(), &target, Some(b"not-a-valid-acsl"));
    let store = ProjectImportStore::open(project.path()).unwrap();
    let mut world = World::new();

    sync_world_shaders(&mut world, &store, &target).unwrap();
}

#[test]
fn sync_world_shaders_merges_project_library_and_resets_when_empty_or_removed() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let key = VariantKey::new("project://unit-test-shader", BTreeSet::new());
    let package = synthetic_package(0x42);

    let encoded = encode_single_variant_acsl(&key, &package);
    write_shader_library_bytes(project.path(), &target, Some(&encoded));

    let base = acacia_editor_shaders::editor_shader_library();
    let base_count = base.len();
    assert!(
        base_count > 0,
        "editor shader library should contain baked engine shaders"
    );
    let first_engine_key = base.iter().next().map(|(key, _)| key.clone()).unwrap();

    let mut world = World::new();
    world.insert_resource(ShaderVariantCache::new(Arc::new(ShaderLibrary::new())));
    world.insert_resource(ShaderModuleStore::new());
    world.insert_resource(PipelineCache::new());

    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert!(world.get_resource::<ShaderModuleStore>().is_some());
    assert!(world.get_resource::<PipelineCache>().is_some());
    {
        let cache = world.resource::<ShaderVariantCache>();
        assert_eq!(cache.library().len(), base_count + 1);
        assert_eq!(cache.library().package(&key).unwrap(), &package);
        assert!(cache.library().package(&first_engine_key).is_ok());
    }

    // An empty compiled project shader library installs the shared base library without cloning.
    write_shader_library_bytes(project.path(), &target, Some(EMPTY_SHADER_LIBRARY));
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    let empty_library_arc = Arc::clone(world.resource::<ShaderVariantCache>().library());
    assert_eq!(empty_library_arc.len(), base_count);
    assert!(empty_library_arc.package(&key).is_err());

    // Removing the project shader library resets the cache to the exact same shared base library.
    write_shader_library_bytes(project.path(), &target, None);
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    {
        let cache = world.resource::<ShaderVariantCache>();
        assert_eq!(cache.library().len(), base_count);
        assert!(Arc::ptr_eq(cache.library(), &empty_library_arc));
        assert!(cache.library().package(&key).is_err());
    }
    assert!(world.get_resource::<ShaderModuleStore>().is_some());
}

#[test]
fn sync_world_shaders_rejects_corrupt_bytes_and_duplicate_variants() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let base = acacia_editor_shaders::editor_shader_library();
    let (engine_key, _) = base
        .iter()
        .next()
        .expect("editor shader library should contain baked engine shaders");
    let mut world = World::new();
    world.insert_resource(ShaderVariantCache::new(base.clone()));

    write_shader_library_bytes(project.path(), &target, Some(b"not-a-valid-acsl"));
    let store = ProjectImportStore::open(project.path()).unwrap();
    let error = sync_world_shaders(&mut world, &store, &target).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("failed to decode compiled project shader library"),
        "{error}"
    );

    let encoded = encode_single_variant_acsl(engine_key, &synthetic_package(0x99));
    write_shader_library_bytes(project.path(), &target, Some(&encoded));
    let store = ProjectImportStore::open(project.path()).unwrap();
    let error = sync_world_shaders(&mut world, &store, &target).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("failed to merge compiled project shader library"),
        "{error}"
    );
}

#[test]
fn sync_world_shaders_prepares_only_when_library_changes() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let key = VariantKey::new("project://unit-test-shader", BTreeSet::new());

    let mut world = World::new();
    // Start with a fresh Arc whose contents equal the shared base library.
    let fresh_base = acacia_editor_shaders::editor_shader_library();
    world.insert_resource(ShaderVariantCache::new(fresh_base));
    world.insert_resource(ShaderModuleStore::new());
    world.insert_resource(PrepareCounter::default());
    ScenePreparers::register(&mut world, count_prepare);

    // Syncing without a project library matches base contents and runs no preparer,
    // while deduplicating onto the shared base Arc.
    write_shader_library_bytes(project.path(), &target, None);
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 0);
    let shared_base = Arc::clone(world.resource::<ShaderVariantCache>().library());

    // An empty project library also leaves the library unchanged.
    write_shader_library_bytes(project.path(), &target, Some(EMPTY_SHADER_LIBRARY));
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 0);
    assert!(Arc::ptr_eq(
        world.resource::<ShaderVariantCache>().library(),
        &shared_base
    ));

    // Installing a project shader library runs scene preparation once.
    let v1 = encode_single_variant_acsl(&key, &synthetic_package(0x11));
    write_shader_library_bytes(project.path(), &target, Some(&v1));
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 1);

    // Re-syncing identical compiled bytes skips scene preparation.
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 1);

    // Changing the compiled artifact package runs scene preparation again.
    let v2 = encode_single_variant_acsl(&key, &synthetic_package(0x22));
    write_shader_library_bytes(project.path(), &target, Some(&v2));
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 2);

    // Removing project shaders restores the shared base and runs scene preparation.
    write_shader_library_bytes(project.path(), &target, Some(EMPTY_SHADER_LIBRARY));
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 3);
    assert!(Arc::ptr_eq(
        world.resource::<ShaderVariantCache>().library(),
        &shared_base
    ));

    // Subsequent empty/absent syncs skip scene preparation.
    write_shader_library_bytes(project.path(), &target, None);
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 3);
}

#[test]
fn sync_world_shaders_propagates_scene_preparer_error() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let key = VariantKey::new("project://failing-preparer-shader", BTreeSet::new());
    let encoded = encode_single_variant_acsl(&key, &synthetic_package(0x55));
    write_shader_library_bytes(project.path(), &target, Some(&encoded));

    let mut world = World::new();
    world.insert_resource(ShaderVariantCache::new(Arc::new(ShaderLibrary::new())));
    ScenePreparers::register(&mut world, fail_prepare);

    let store = ProjectImportStore::open(project.path()).unwrap();
    let error = sync_world_shaders(&mut world, &store, &target).unwrap_err();
    assert!(
        error.to_string().contains("failed to prepare world after shader swap")
            && error.to_string().contains("preparer failed"),
        "{error}"
    );
}

#[test]
fn sync_world_shaders_preserves_merged_library_arc_when_bytes_are_unchanged() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let key = VariantKey::new("project://unit-test-shader", BTreeSet::new());

    let mut world = World::new();
    world.insert_resource(ShaderVariantCache::new(acacia_editor_shaders::editor_shader_library()));
    world.insert_resource(ShaderModuleStore::new());
    world.insert_resource(PrepareCounter::default());
    ScenePreparers::register(&mut world, count_prepare);

    let encoded = encode_single_variant_acsl(&key, &synthetic_package(0x33));
    write_shader_library_bytes(project.path(), &target, Some(&encoded));
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 1);
    let installed_arc = Arc::clone(world.resource::<ShaderVariantCache>().library());

    // Re-syncing identical non-empty project shader bytes builds a fresh merged
    // Arc during decoding, so equality must keep the already-installed Arc.
    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 1);
    assert!(
        Arc::ptr_eq(world.resource::<ShaderVariantCache>().library(), &installed_arc),
        "re-syncing identical project shader bytes must keep the existing library Arc"
    );
}

fn publish_test_records(
    project_root: &Path,
    target: &ImportTarget,
    records: &[(&str, &str, &[u8], &[AssetId])],
) -> Vec<AssetId> {
    let mut write = ProjectImportStore::begin_write(project_root).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let mut staged_paths = Vec::with_capacity(records.len());
    let mut ids = Vec::with_capacity(records.len());
    for (index, (path, type_name, bytes, _)) in records.iter().enumerate() {
        let id = write.registry_mut().register_authored_source(path, *type_name).unwrap();
        let staged = savepoint.output_dir().join(format!("item-{index}.bin"));
        std::fs::write(&staged, bytes).unwrap();
        staged_paths.push(staged);
        ids.push(id);
    }
    let prepared = savepoint.prepare(&staged_paths).unwrap();
    let digests: Vec<_> = prepared
        .outputs()
        .map(|output| output.object_sha256().clone())
        .collect();
    for ((id, digest), (path, type_name, bytes, deps)) in ids.iter().copied().zip(digests).zip(records.iter()) {
        let asset_dependencies: Vec<_> = deps
            .iter()
            .copied()
            .map(|dep| ImportAssetDependency::new(dep, None, Vec::new()).unwrap())
            .collect();
        write
            .manifest_mut(target)
            .upsert(ImportRecord {
                action: ImportActionIdentity::new(
                    ImportPrimaryInput::new(id, AssetKey::project(*path).unwrap(), hash_bytes(bytes)).unwrap(),
                    vec![],
                    asset_dependencies,
                    ImporterSettings::empty(),
                    target.clone(),
                    ImporterActionIdentity::new(
                        "test",
                        "1",
                        "data",
                        "acacia-rendering-editor",
                        "test-engine",
                        ImporterImplementation::BuiltIn,
                    )
                    .unwrap(),
                )
                .unwrap(),
                outputs: vec![ManifestOutput {
                    asset_id: id,
                    subasset: None,
                    type_name: (*type_name).into(),
                    object_sha256: digest,
                    dependencies: deps.to_vec(),
                    references: Vec::new(),
                }],
            })
            .unwrap();
    }
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    ids
}

struct TrackedBytes(Handle<Bytes>);
impl Resource for TrackedBytes {}

fn verify_refreshed_bytes_before_prepare(world: &mut World) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if world.resource::<AssetServer>().has_pending_import_refreshes() {
        return Err("pending import refreshes were not settled before scene preparation".into());
    }
    let loaded = world
        .resource::<TrackedBytes>()
        .0
        .get()
        .ok_or("tracked asset was not loaded before scene preparation")?;
    if loaded.bytes() != b"v2" {
        return Err(format!("tracked asset kept stale bytes {:?} instead of v2", loaded.bytes()).into());
    }
    world.resource_mut::<PrepareCounter>().0 += 1;
    Ok(())
}

#[test]
fn sync_world_shaders_settles_multi_step_pending_import_refreshes_before_preparing() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let initial_ids = publish_test_records(
        project.path(),
        &target,
        &[("assets/root.bin", Bytes::TYPE_NAME, b"v1", &[])],
    );
    let root_id = initial_ids[0];
    let store = Arc::new(ProjectImportStore::open(project.path()).unwrap());

    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    acacia_loader::development::mount_project_imports(&mut server, Arc::clone(&store), target.clone()).unwrap();
    let root_handle = server.load::<Bytes>(root_id);
    while root_handle.state() == AssetState::Loading {
        server.process_dependencies();
        std::thread::yield_now();
    }
    assert_eq!(root_handle.get().unwrap().bytes(), b"v1");

    let mut world = World::new();
    world.insert_resource(ShaderVariantCache::new(acacia_editor_shaders::editor_shader_library()));
    world.insert_resource(ShaderModuleStore::new());
    world.insert_resource(server);
    world.insert_resource(TrackedBytes(root_handle.clone()));
    world.insert_resource(PrepareCounter::default());
    ScenePreparers::register(&mut world, verify_refreshed_bytes_before_prepare);

    // Publish a reload of `root.bin` that depends on `mid.bin`, which in turn
    // depends on `leaf.bin`, so one `process_dependencies()` call parks the
    // reload in `pending_completions` and settling must loop more than once.
    let updated_ids = publish_test_records(
        project.path(),
        &target,
        &[("assets/leaf.bin", Bytes::TYPE_NAME, b"leaf", &[])],
    );
    let leaf_id = updated_ids[0];
    let mid_ids = publish_test_records(
        project.path(),
        &target,
        &[("assets/mid.bin", Bytes::TYPE_NAME, b"mid", &[leaf_id])],
    );
    let mid_id = mid_ids[0];
    publish_test_records(
        project.path(),
        &target,
        &[("assets/root.bin", Bytes::TYPE_NAME, b"v2", &[mid_id])],
    );

    let key = VariantKey::new("project://refresh-settle-shader", BTreeSet::new());
    let encoded = encode_single_variant_acsl(&key, &synthetic_package(0x66));
    write_shader_library_bytes(project.path(), &target, Some(&encoded));
    let store = Arc::new(ProjectImportStore::open(project.path()).unwrap());
    acacia_loader::development::mount_project_imports(
        &mut world.resource_mut::<AssetServer>(),
        Arc::clone(&store),
        target.clone(),
    )
    .unwrap();
    assert!(world.resource::<AssetServer>().has_pending_import_refreshes());

    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 1);
    assert!(!world.resource::<AssetServer>().has_pending_import_refreshes());
    assert_eq!(root_handle.get().unwrap().bytes(), b"v2");
}

#[cfg(feature = "host")]
#[test]
fn prepare_world_after_hydration_prepares_for_hydrated_materials_or_loading_authored_shaders() {
    let project = tempfile::tempdir().unwrap();
    let target = ImportTarget::editor();
    let mut world = World::new();
    let mut server = AssetServer::new();
    server.register_loader(BytesLoader);
    server.register_loader(ShaderLoader);
    world.insert_resource(server);
    world.insert_resource(PrepareCounter::default());
    ScenePreparers::register(&mut world, count_prepare);

    // No loading authored shaders and zero hydrated materials skips preparation.
    super::prepare_world_after_hydration(&mut world, 0).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 0);

    // Nonzero hydrated materials triggers scene preparation without loading shaders.
    super::prepare_world_after_hydration(&mut world, 2).unwrap();
    assert_eq!(world.resource::<PrepareCounter>().0, 1);

    // A loading authored shader with zero hydrated materials settles the shader
    // and triggers scene preparation.
    let dep_ids = publish_test_records(
        project.path(),
        &target,
        &[("assets/shader_dep.bin", Bytes::TYPE_NAME, b"dep", &[])],
    );
    let dep_id = dep_ids[0];
    let shader_bytes = acacia_shader::engine::encode_shader(&acacia_shader::engine::new_shader(VariantKey::new(
        "project://hydration-shader",
        BTreeSet::new(),
    )))
    .unwrap();
    let shader_ids = publish_test_records(
        project.path(),
        &target,
        &[("assets/hydration.wgsl", Shader::TYPE_NAME, &shader_bytes, &[dep_id])],
    );
    let shader_id = shader_ids[0];
    let store = Arc::new(ProjectImportStore::open(project.path()).unwrap());
    acacia_loader::development::mount_project_imports(&mut world.resource_mut::<AssetServer>(), store, target).unwrap();
    let shader_handle = world.resource::<AssetServer>().load::<Shader>(shader_id);
    assert_eq!(shader_handle.state(), AssetState::Loading);

    super::prepare_world_after_hydration(&mut world, 0).unwrap();
    assert_eq!(shader_handle.state(), AssetState::Loaded);
    assert_eq!(world.resource::<PrepareCounter>().0, 2);
}
