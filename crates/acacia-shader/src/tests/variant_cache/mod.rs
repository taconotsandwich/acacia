use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use acacia_gpu::{
    BindGroupStore, GpuDevice, GpuShaderModuleId, PipelineCache, ShaderArtifactPackage, ShaderEntryPoint,
    ShaderModuleStore,
};
use acacia_gpu_test_support::GpuTestHarness;
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderAbi, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId,
    ShaderStage, ShaderStages,
};
use acacia_rhi_wgpu::{WgpuBackendAbi, encode_wgpu_backend_abi};

use super::{ShaderLibrary, ShaderLibraryError, ShaderVariantCache, VariantKey};

const VALID_WGSL: &str = r#"@vertex
fn vs_main() -> @builtin(position) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}"#;

static GPU: GpuTestHarness = GpuTestHarness::new();

fn wgpu_test_device(harness: &'static GpuTestHarness) -> Option<GpuDevice> {
    harness.get_or_probe(|| {
        let device = GpuDevice::new_with_backend_factory(
            None,
            &acacia_gpu_test_support::gpu_test_graphics_config(),
            "wgpu",
            Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
        )?;
        acacia_gpu_test_support::validate_gpu_test_adapter(device)
    })
}

fn package(namespace: u64) -> ShaderArtifactPackage {
    let id = ShaderEntryPointId::new(namespace, 1).unwrap();
    let mut package_digest = [1; 32];
    package_digest[..8].copy_from_slice(&namespace.to_le_bytes());
    let mut artifact_digest = [2; 32];
    artifact_digest[..8].copy_from_slice(&namespace.to_le_bytes());
    let interface_digest = [3; 32];
    let abi = WgpuBackendAbi {
        shader: ShaderAbi {
            interface_digest,
            entry_points: vec![ShaderAbiEntry {
                id,
                stage: ShaderStage::Vertex,
                emitted_symbol: "vs_main".to_string(),
                extension: (),
            }],
        },
        overrides: Vec::new(),
        immediate_data_size: 0,
        immediate_stages: ShaderStages::empty(),
    };
    ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest,
            artifact_digest,
            interface_digest,
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::WGPU_WGSL,
                payload: VALID_WGSL.as_bytes().into(),
                backend_abi: encode_wgpu_backend_abi(&abi).unwrap().into(),
            },
        }],
        vec![ShaderEntryPoint {
            stage: ShaderStage::Vertex,
            name: "vs_main".to_string(),
            id,
        }],
        Vec::new(),
    )
    .unwrap()
}

fn pipeline(
    gpu: &GpuDevice,
    modules: &ShaderModuleStore,
    cache: &mut PipelineCache,
    module: GpuShaderModuleId,
) -> acacia_gpu::GpuRenderPipelineId {
    cache
        .get_or_create_render(
            gpu,
            modules,
            &BindGroupStore::new(),
            &acacia_gpu::CachedRenderPipelineDesc {
                label: "replacement depth pass",
                layout: &[],
                vertex: acacia_gpu::CachedVertexState {
                    shader: module,
                    entry_point: "vs_main",
                    buffers: &[],
                },
                fragment: None,
                primitive: Default::default(),
                depth_stencil: Some(acacia_rhi::DepthStencilState {
                    format: acacia_rhi::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(acacia_core::CompareFunction::Always),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
            },
        )
        .unwrap()
}

#[test]
fn variant_key_equality_hash_and_order_are_define_sensitive() {
    let defines_x: BTreeSet<String> = ["FEATURE_X".to_string()].into_iter().collect();
    let defines_y: BTreeSet<String> = ["FEATURE_Y".to_string()].into_iter().collect();
    let key_a = VariantKey::new("test", defines_x.clone());
    let key_b = VariantKey::new("test", defines_x);
    let key_c = VariantKey::new("test", defines_y);

    assert_eq!(key_a, key_b);
    assert_ne!(key_a, key_c);
    assert_ne!(key_a.cmp(&key_c), std::cmp::Ordering::Equal);

    let mut map = HashMap::new();
    map.insert(key_a.clone(), 42);
    assert_eq!(map.get(&key_b), Some(&42));

    let mut hasher_a = std::collections::hash_map::DefaultHasher::new();
    let mut hasher_b = std::collections::hash_map::DefaultHasher::new();
    key_a.hash(&mut hasher_a);
    key_b.hash(&mut hasher_b);
    assert_eq!(hasher_a.finish(), hasher_b.finish());
}

#[test]
fn baked_library_rejects_missing_and_duplicate_variants() {
    let key = VariantKey::new("one", BTreeSet::new());
    let mut library = ShaderLibrary::new();
    library.insert(key.clone(), package(7)).unwrap();
    assert!(library.package(&key).is_ok());
    assert!(library.package(&VariantKey::new("missing", BTreeSet::new())).is_err());
    assert!(library.insert(key, package(8)).is_err());
}

#[test]
fn cache_reuses_baked_module_and_clear_releases_it() {
    let Some(gpu) = wgpu_test_device(&GPU) else {
        return;
    };
    let key = VariantKey::new("valid", BTreeSet::new());
    let library = ShaderLibrary::from_packages([(key.clone(), package(9))]).unwrap();
    let mut cache = ShaderVariantCache::new(Arc::new(library));
    let mut store = ShaderModuleStore::new();
    let mut pipelines = PipelineCache::new();

    let first = cache.get_or_create(&key, &gpu, &mut store).unwrap();
    let second = cache.get_or_create(&key, &gpu, &mut store).unwrap();
    assert_eq!(first, second);
    assert_eq!(cache.len(), 1);

    cache.clear(&mut store, &mut pipelines);
    assert!(cache.is_empty());
    assert!(store.get(first).is_err());

    let recreated = cache.get_or_create(&key, &gpu, &mut store).unwrap();
    assert_ne!(first, recreated);
}

#[test]
fn different_baked_variants_create_different_modules() {
    let Some(gpu) = wgpu_test_device(&GPU) else {
        return;
    };
    let plain = VariantKey::new("variant", BTreeSet::new());
    let defined = VariantKey::new("variant", ["FEATURE".to_string()].into_iter().collect());
    let library = ShaderLibrary::from_packages([(plain.clone(), package(10)), (defined.clone(), package(11))]).unwrap();
    let mut cache = ShaderVariantCache::new(Arc::new(library));
    let mut store = ShaderModuleStore::new();

    let plain_handle = cache.get_or_create(&plain, &gpu, &mut store).unwrap();
    let defined_handle = cache.get_or_create(&defined, &gpu, &mut store).unwrap();
    assert_ne!(plain_handle, defined_handle);
}

#[test]
fn merge_from_combines_distinct_variants_and_round_trips() {
    let engine_plain = VariantKey::new("engine", BTreeSet::new());
    let shared_a = VariantKey::new("shared", ["ALPHA".to_string()].into_iter().collect());
    let shared_b = VariantKey::new("shared", ["BETA".to_string()].into_iter().collect());
    let project_plain = VariantKey::new("project", BTreeSet::new());

    let pkg_engine = package(1);
    let pkg_shared_a = package(2);
    let pkg_shared_b = package(3);
    let pkg_project = package(4);

    let mut base = ShaderLibrary::from_packages([
        (engine_plain.clone(), pkg_engine.clone()),
        (shared_a.clone(), pkg_shared_a.clone()),
    ])
    .unwrap();
    let other = ShaderLibrary::from_packages([
        (shared_b.clone(), pkg_shared_b.clone()),
        (project_plain.clone(), pkg_project.clone()),
    ])
    .unwrap();

    base.merge_from(&other).unwrap();
    base.merge_from(&ShaderLibrary::new()).unwrap();

    assert_eq!(base.len(), 4);
    assert_eq!(base.package(&engine_plain).unwrap(), &pkg_engine);
    assert_eq!(base.package(&shared_a).unwrap(), &pkg_shared_a);
    assert_eq!(base.package(&shared_b).unwrap(), &pkg_shared_b);
    assert_eq!(base.package(&project_plain).unwrap(), &pkg_project);

    let encoded = base.encode().unwrap();
    let decoded = ShaderLibrary::decode(&encoded).unwrap();
    assert_eq!(decoded.len(), 4);
    assert_eq!(decoded.package(&engine_plain).unwrap(), &pkg_engine);
    assert_eq!(decoded.package(&shared_a).unwrap(), &pkg_shared_a);
    assert_eq!(decoded.package(&shared_b).unwrap(), &pkg_shared_b);
    assert_eq!(decoded.package(&project_plain).unwrap(), &pkg_project);

    let mut empty = ShaderLibrary::new();
    empty.merge_from(&other).unwrap();
    assert_eq!(empty.len(), 2);
    assert_eq!(empty.package(&shared_b).unwrap(), &pkg_shared_b);
    assert_eq!(empty.package(&project_plain).unwrap(), &pkg_project);
}

#[test]
fn merge_from_rejects_duplicate_key_and_leaves_target_unchanged() {
    let existing_only = VariantKey::new("base_only", BTreeSet::new());
    let duplicate = VariantKey::new(
        "middle",
        ["ALPHA".to_string(), "BETA".to_string()].into_iter().collect(),
    );
    let before = VariantKey::new("aaa_before", BTreeSet::new());
    let after = VariantKey::new("zzz_after", BTreeSet::new());

    let pkg_existing = package(10);
    let pkg_dup_base = package(11);
    let pkg_before = package(12);
    let pkg_dup_other = package(13);
    let pkg_after = package(14);

    let mut base = ShaderLibrary::from_packages([
        (existing_only.clone(), pkg_existing.clone()),
        (duplicate.clone(), pkg_dup_base.clone()),
    ])
    .unwrap();
    let other = ShaderLibrary::from_packages([
        (before.clone(), pkg_before),
        (duplicate.clone(), pkg_dup_other),
        (after.clone(), pkg_after),
    ])
    .unwrap();

    let err = base.merge_from(&other).unwrap_err();
    assert_eq!(
        err,
        ShaderLibraryError::DuplicateVariant {
            shader: "middle".to_string(),
            defines: "ALPHA,BETA".to_string(),
        }
    );
    assert_eq!(base.len(), 2);
    assert_eq!(base.package(&existing_only).unwrap(), &pkg_existing);
    assert_eq!(base.package(&duplicate).unwrap(), &pkg_dup_base);
    assert!(base.package(&before).is_err());
    assert!(base.package(&after).is_err());

    let identical_dup = ShaderLibrary::from_packages([(duplicate.clone(), pkg_dup_base.clone())]).unwrap();
    assert_eq!(
        base.merge_from(&identical_dup).unwrap_err(),
        ShaderLibraryError::DuplicateVariant {
            shader: "middle".to_string(),
            defines: "ALPHA,BETA".to_string(),
        }
    );
    assert_eq!(base.len(), 2);
}

#[test]
fn replace_library_updates_library_without_store() {
    let initial =
        Arc::new(ShaderLibrary::from_packages([(VariantKey::new("a", BTreeSet::new()), package(15))]).unwrap());
    let updated =
        Arc::new(ShaderLibrary::from_packages([(VariantKey::new("b", BTreeSet::new()), package(16))]).unwrap());
    let mut cache = ShaderVariantCache::new(Arc::clone(&initial));
    assert!(Arc::ptr_eq(cache.library(), &initial));

    cache.replace_library(Arc::clone(&initial), None, None);
    assert!(Arc::ptr_eq(cache.library(), &initial));

    cache.replace_library(Arc::clone(&updated), None, None);
    assert!(Arc::ptr_eq(cache.library(), &updated));
    assert!(cache.is_empty());
}

#[test]
fn replace_library_keeps_unchanged_modules_and_invalidates_changed_or_removed_ones() {
    let Some(gpu) = wgpu_test_device(&GPU) else {
        return;
    };
    let unchanged_key = VariantKey::new("engine", BTreeSet::new());
    let changed_key = VariantKey::new("project_changed", BTreeSet::new());
    let removed_key = VariantKey::new("project_removed", BTreeSet::new());
    let added_key = VariantKey::new("project_added", BTreeSet::new());

    let initial = ShaderLibrary::from_packages([
        (unchanged_key.clone(), package(20)),
        (changed_key.clone(), package(21)),
        (removed_key.clone(), package(22)),
    ])
    .unwrap();
    let mut cache = ShaderVariantCache::new(Arc::new(initial));
    let mut store = ShaderModuleStore::new();

    let unchanged_before = cache.get_or_create(&unchanged_key, &gpu, &mut store).unwrap();
    let changed_before = cache.get_or_create(&changed_key, &gpu, &mut store).unwrap();
    let removed_before = cache.get_or_create(&removed_key, &gpu, &mut store).unwrap();

    let updated = Arc::new(
        ShaderLibrary::from_packages([
            (unchanged_key.clone(), package(20)),
            (changed_key.clone(), package(23)),
            (added_key.clone(), package(24)),
        ])
        .unwrap(),
    );
    cache.replace_library(Arc::clone(&updated), Some(&mut store), None);

    assert!(Arc::ptr_eq(cache.library(), &updated));
    assert!(store.get(unchanged_before).is_ok());
    assert!(store.get(changed_before).is_err());
    assert!(store.get(removed_before).is_err());
    assert_eq!(cache.len(), 1);
    assert_eq!(
        cache.get_or_create(&unchanged_key, &gpu, &mut store).unwrap(),
        unchanged_before
    );
    let changed_after = cache.get_or_create(&changed_key, &gpu, &mut store).unwrap();
    assert_ne!(changed_after, changed_before);
    assert!(cache.get_or_create(&removed_key, &gpu, &mut store).is_err());
    let added_handle = cache.get_or_create(&added_key, &gpu, &mut store).unwrap();

    cache.replace_library(Arc::clone(&updated), Some(&mut store), None);
    assert_eq!(cache.len(), 3);
    assert!(store.get(unchanged_before).is_ok());
    assert!(store.get(changed_after).is_ok());
    assert!(store.get(added_handle).is_ok());
}

#[test]
fn replace_library_without_store_evicts_changed_entries_without_destroying_handles() {
    let Some(gpu) = wgpu_test_device(&GPU) else {
        return;
    };
    let unchanged_key = VariantKey::new("engine", BTreeSet::new());
    let changed_key = VariantKey::new("project_changed", BTreeSet::new());
    let removed_key = VariantKey::new("project_removed", BTreeSet::new());

    let initial = ShaderLibrary::from_packages([
        (unchanged_key.clone(), package(30)),
        (changed_key.clone(), package(31)),
        (removed_key.clone(), package(32)),
    ])
    .unwrap();
    let mut cache = ShaderVariantCache::new(Arc::new(initial));
    let mut store = ShaderModuleStore::new();

    let unchanged_before = cache.get_or_create(&unchanged_key, &gpu, &mut store).unwrap();
    let changed_before = cache.get_or_create(&changed_key, &gpu, &mut store).unwrap();
    let removed_before = cache.get_or_create(&removed_key, &gpu, &mut store).unwrap();

    let updated =
        ShaderLibrary::from_packages([(unchanged_key.clone(), package(30)), (changed_key.clone(), package(33))])
            .unwrap();
    cache.replace_library(Arc::new(updated), None, None);

    assert_eq!(cache.len(), 1);
    assert!(store.get(unchanged_before).is_ok());
    assert!(store.get(changed_before).is_ok());
    assert!(store.get(removed_before).is_ok());
    assert_eq!(
        cache.get_or_create(&unchanged_key, &gpu, &mut store).unwrap(),
        unchanged_before
    );
    let changed_after = cache.get_or_create(&changed_key, &gpu, &mut store).unwrap();
    assert_ne!(changed_after, changed_before);
    assert!(cache.get_or_create(&removed_key, &gpu, &mut store).is_err());
}

#[test]
fn replacement_preserves_equal_packages_and_invalidates_changed_and_removed_variants() {
    static REPLACEMENT_GPU: GpuTestHarness = GpuTestHarness::new();
    let Some(gpu) = wgpu_test_device(&REPLACEMENT_GPU) else {
        return;
    };
    let gpu = gpu.with_pipeline_waiting(true);
    let changed = VariantKey::new("project://shader", BTreeSet::new());
    let unchanged = VariantKey::new("project://shader", ["FEATURE".to_string()].into());
    let removed = VariantKey::new("project://removed", BTreeSet::new());
    let added = VariantKey::new("project://added", BTreeSet::new());
    let original = Arc::new(
        ShaderLibrary::from_packages([
            (changed.clone(), package(12)),
            (unchanged.clone(), package(13)),
            (removed.clone(), package(14)),
        ])
        .unwrap(),
    );
    let mut cache = ShaderVariantCache::new(original.clone());
    let mut store = ShaderModuleStore::new();
    let mut pipelines = gpu.pipeline_cache();
    let old_changed = cache.get_or_create(&changed, &gpu, &mut store).unwrap();
    let old_unchanged = cache.get_or_create(&unchanged, &gpu, &mut store).unwrap();
    let old_removed = cache.get_or_create(&removed, &gpu, &mut store).unwrap();
    let old_module = store.get(old_changed).unwrap().clone();
    let old_pipeline = pipeline(&gpu, &store, &mut pipelines, old_changed);
    let unchanged_pipeline = pipeline(&gpu, &store, &mut pipelines, old_unchanged);
    let mut descriptors = package(15).artifacts().to_vec();
    descriptors[0].package_digest = [15; 32];
    descriptors[0].artifact_digest = [16; 32];
    let updated = ShaderArtifactPackage::new(descriptors, package(15).entries().to_vec(), Vec::new()).unwrap();
    let replacement = Arc::new(
        ShaderLibrary::from_packages([
            (changed.clone(), updated),
            (unchanged.clone(), package(13)),
            (added.clone(), package(16)),
        ])
        .unwrap(),
    );

    cache.replace_library(replacement.clone(), Some(&mut store), Some(&mut pipelines));
    assert!(Arc::ptr_eq(cache.library(), &replacement));
    assert!(original.package(&removed).is_ok());
    assert_eq!(cache.len(), 1);
    assert!(store.get(old_changed).is_err());
    assert!(store.get(old_removed).is_err());
    assert!(pipelines.get_render(old_pipeline).is_err());
    assert!(pipelines.get_render(unchanged_pipeline).is_ok());
    assert_eq!(
        cache.get_or_create(&unchanged, &gpu, &mut store).unwrap(),
        old_unchanged
    );
    let before = gpu.pipeline_cache().statistics().shader_builds;
    let next = cache.get_or_create(&changed, &gpu, &mut store).unwrap();
    assert_ne!(next, old_changed);
    assert_eq!(gpu.pipeline_cache().statistics().shader_builds, before + 1);
    let next_pipeline = pipeline(&gpu, &store, &mut pipelines, next);
    assert_ne!(next_pipeline, old_pipeline);
    assert!(pipelines.get_render(next_pipeline).is_ok());
    drop(old_module);
    assert!(cache.get_or_create(&removed, &gpu, &mut store).is_err());
    assert!(cache.get_or_create(&added, &gpu, &mut store).is_ok());
    let retained = cache.get_or_create(&changed, &gpu, &mut store).unwrap();
    cache.replace_library(replacement, Some(&mut store), Some(&mut pipelines));
    assert_eq!(cache.get_or_create(&changed, &gpu, &mut store).unwrap(), retained);
}
