use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use acacia_asset::{CompiledShaderLibrary, ImportTarget, ProjectImportStore};
use acacia_ecs::{Resource, World};
use acacia_gpu::{ShaderArtifactPackage, ShaderEntryPoint, ShaderModuleStore};
use acacia_node::ScenePreparers;
use acacia_rhi::{ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage};
use acacia_shader::{EMPTY_SHADER_LIBRARY, ShaderLibrary, ShaderVariantCache, VariantKey};

use super::sync_world_shaders;

#[derive(Default)]
struct PrepareCounter(usize);

impl Resource for PrepareCounter {}

fn count_prepare(world: &mut World) -> Result<(), String> {
    world.resource_mut::<PrepareCounter>().0 += 1;
    Ok(())
}

fn fail_prepare(_world: &mut World) -> Result<(), String> {
    Err("preparer failed".to_string())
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
    body.extend_from_slice(&descriptor.artifact.backend.get().to_le_bytes());
    body.extend_from_slice(&descriptor.artifact.format.get().to_le_bytes());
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

    let store = ProjectImportStore::open(project.path()).unwrap();
    sync_world_shaders(&mut world, &store, &target).unwrap();
    assert!(world.get_resource::<ShaderModuleStore>().is_some());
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
