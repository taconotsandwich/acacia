//! Runtime integration gates for build-time baked shaders.

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::AssetId;
use acacia_gpu::{
    ComputeKernelDescriptor, ComputeShaderMetadata, ComputeShaderPackage, ComputeStorageBufferLayout,
    ShaderArtifactPackage, ShaderEntryPoint,
};
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderAbi, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId,
    ShaderStage, ShaderStages,
};
use acacia_rhi_wgpu::{WgpuBackendAbi, encode_wgpu_backend_abi};
use acacia_shader::{Shader, ShaderLibrary, ShaderPlugin, ShaderVariantCache, VariantKey};

const COMPUTE_WGSL: &str = r#"@group(0) @binding(0)
var<storage, read_write> values: array<f32>;

@compute @workgroup_size(8, 1, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    values[id.x] = values[id.x] + 1.0;
}
"#;

fn fixture() -> (Shader, Arc<ShaderLibrary>) {
    let key = VariantKey::new("project://fixture", BTreeSet::new());
    let entry_id = ShaderEntryPointId::new(41, 1).unwrap();
    let interface_digest = [3; 32];
    let abi = WgpuBackendAbi {
        shader: ShaderAbi {
            interface_digest,
            entry_points: vec![ShaderAbiEntry {
                id: entry_id,
                stage: ShaderStage::Compute,
                emitted_symbol: "main".to_string(),
                extension: (),
            }],
        },
        overrides: Vec::new(),
        immediate_data_size: 0,
        immediate_stages: ShaderStages::empty(),
    };
    let package = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: Some("fixture".to_string()),
            package_digest: [1; 32],
            artifact_digest: [2; 32],
            interface_digest,
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::WGPU_WGSL,
                payload: COMPUTE_WGSL.as_bytes().into(),
                backend_abi: encode_wgpu_backend_abi(&abi).unwrap().into(),
            },
        }],
        vec![ShaderEntryPoint {
            stage: ShaderStage::Compute,
            name: "main".to_string(),
            id: entry_id,
        }],
        Vec::new(),
    )
    .unwrap();
    let library = Arc::new(ShaderLibrary::from_packages([(key.clone(), package)]).unwrap());
    let metadata = ComputeShaderMetadata::new(
        vec![ComputeKernelDescriptor {
            name: "main".to_string(),
            workgroup_size: [8, 1, 1],
            bindings: vec![0],
        }],
        Vec::new(),
        vec![ComputeStorageBufferLayout {
            name: "values".to_string(),
            binding: 0,
            read_only: false,
        }],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        0,
    )
    .unwrap();
    (acacia_shader::engine::new_shader_with_compute(key, metadata), library)
}

#[test]
fn baked_asset_round_trips_through_registered_loader() {
    let (asset, library) = fixture();
    let encoded = acacia_shader::engine::encode_shader(&asset).unwrap();
    assert_eq!(&encoded[..4], b"ACSA");
    assert!(!encoded.windows(b"@compute".len()).any(|window| window == b"@compute"));

    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(ShaderPlugin::new(library));
    let handle = app
        .world
        .resource_mut::<acacia_loader::AssetServer>()
        .load_from_bytes::<Shader>(AssetId::new(), &encoded);

    assert!(acacia_loader::engine::handle_error(&handle).is_none());
    assert_eq!(handle.get().unwrap().as_ref(), &asset);
}

#[test]
fn baked_asset_instantiates_compute_package_from_same_library_key() {
    let (asset, library) = fixture();
    let package: ComputeShaderPackage = acacia_shader::engine::shader_compute_package(&asset, &library).unwrap();

    assert_eq!(package.kernels()[0].name, "main");
    assert_eq!(package.kernels()[0].workgroup_size, [8, 1, 1]);
    assert!(package.shader().artifact(BackendId::WGPU).is_some());
}

#[test]
fn plugin_installs_the_exact_baked_library() {
    let (_, library) = fixture();
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(ShaderPlugin::new(Arc::clone(&library)));

    let cache = app.world.resource::<ShaderVariantCache>();
    assert!(Arc::ptr_eq(cache.library(), &library));
}

#[test]
fn raw_wgsl_cannot_enter_the_runtime_asset_loader() {
    let (_, library) = fixture();
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(ShaderPlugin::new(library));
    let handle = app
        .world
        .resource_mut::<acacia_loader::AssetServer>()
        .load_from_bytes::<Shader>(AssetId::new(), COMPUTE_WGSL.as_bytes());

    assert!(handle.get().is_none());
    assert!(acacia_loader::engine::handle_error(&handle).is_some());
}
