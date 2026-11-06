use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use acacia_gpu::{GpuDevice, ShaderArtifactPackage, ShaderEntryPoint, ShaderModuleStore};
use acacia_gpu_test_support::GpuTestHarness;
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderAbi, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor,
    ShaderEntryPointId, ShaderStage, ShaderStages,
};
use acacia_rhi_wgpu::{WgpuBackendAbi, encode_wgpu_backend_abi};

use super::{ShaderLibrary, ShaderVariantCache, VariantKey};

const VALID_WGSL: &str = r#"@vertex
fn vs_main() -> @builtin(position) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}"#;

fn wgpu_test_device() -> Option<GpuDevice> {
    static GPU: GpuTestHarness = GpuTestHarness::new();
    GPU.get_or_probe(|| {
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
            package_digest: [1; 32],
            artifact_digest: [2; 32],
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
    assert!(
        library
            .package(&VariantKey::new("missing", BTreeSet::new()))
            .is_err()
    );
    assert!(library.insert(key, package(8)).is_err());
}

#[test]
fn cache_reuses_baked_module_and_clear_releases_it() {
    let Some(gpu) = wgpu_test_device() else {
        return;
    };
    let key = VariantKey::new("valid", BTreeSet::new());
    let library = ShaderLibrary::from_packages([(key.clone(), package(9))]).unwrap();
    let mut cache = ShaderVariantCache::new(Arc::new(library));
    let mut store = ShaderModuleStore::new();

    let first = cache.get_or_create(&key, &gpu, &mut store).unwrap();
    let second = cache.get_or_create(&key, &gpu, &mut store).unwrap();
    assert_eq!(first, second);
    assert_eq!(cache.len(), 1);

    cache.clear(&mut store);
    assert!(cache.is_empty());
    assert!(store.get(first).is_err());

    let recreated = cache.get_or_create(&key, &gpu, &mut store).unwrap();
    assert_ne!(first, recreated);
}

#[test]
fn different_baked_variants_create_different_modules() {
    let Some(gpu) = wgpu_test_device() else {
        return;
    };
    let plain = VariantKey::new("variant", BTreeSet::new());
    let defined = VariantKey::new("variant", ["FEATURE".to_string()].into_iter().collect());
    let library = ShaderLibrary::from_packages([
        (plain.clone(), package(10)),
        (defined.clone(), package(11)),
    ])
    .unwrap();
    let mut cache = ShaderVariantCache::new(Arc::new(library));
    let mut store = ShaderModuleStore::new();

    let plain_handle = cache.get_or_create(&plain, &gpu, &mut store).unwrap();
    let defined_handle = cache.get_or_create(&defined, &gpu, &mut store).unwrap();
    assert_ne!(plain_handle, defined_handle);
}
