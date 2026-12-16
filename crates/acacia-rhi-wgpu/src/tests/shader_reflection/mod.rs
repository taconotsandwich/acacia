use acacia_rhi::{ShaderAbiCore, ShaderAbiEntry, ShaderEntryPointId, ShaderStage, ShaderStages};

use super::*;
use crate::WgpuBackendAbi;

#[test]
fn reflection_derives_checked_per_entry_workgroup_storage_size() {
    // Old wgpu: reflected no storage size and skipped the limit; old Metal: carried a checked per-entry ABI size.
    let module = naga::front::wgsl::parse_str(
        "var<workgroup> first: array<u32, 4>;\n\
             var<workgroup> second: vec4<u32>;\n\
             @compute @workgroup_size(1)\n\
             fn uses_first() { first[0] = 1u; }\n\
             @compute @workgroup_size(1)\n\
             fn uses_both() { first[0] = second.x; }",
    )
    .expect("test WGSL parses");
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("test WGSL validates");
    let abi = WgpuBackendAbi {
        shader: ShaderAbiCore {
            interface_digest: [1; 32],
            entry_points: vec![
                ShaderAbiEntry {
                    id: ShaderEntryPointId::new(1, 1).expect("nonzero entry point"),
                    stage: ShaderStage::Compute,
                    emitted_symbol: "uses_first".to_string(),
                    extension: (),
                },
                ShaderAbiEntry {
                    id: ShaderEntryPointId::new(1, 2).expect("nonzero entry point"),
                    stage: ShaderStage::Compute,
                    emitted_symbol: "uses_both".to_string(),
                    extension: (),
                },
            ],
        },
        overrides: Vec::new(),
        immediate_data_size: 0,
        immediate_stages: ShaderStages::empty(),
    };
    let interfaces = reflect_entry_interfaces(&abi, &module, &info).unwrap();
    assert_eq!(interfaces[0].workgroup_memory_size, 16);
    assert_eq!(interfaces[1].workgroup_memory_size, 32);
    let error = add_workgroup_memory_size(u32::MAX, 1).unwrap_err();
    match error {
        RhiError::ShaderRejected(source) => {
            assert!(matches!(
                source.downcast_ref::<WgpuShaderError>(),
                Some(WgpuShaderError::WorkgroupMemorySizeOverflow {
                    current: u32::MAX,
                    additional: 1,
                })
            ));
        }
        other => panic!("expected ShaderRejected, got {other:?}"),
    }
}

#[test]
fn storage_access_and_bgra8_format_round_trip() {
    assert_eq!(
        storage_access(naga::StorageAccess::LOAD).unwrap(),
        StorageTextureAccess::ReadOnly
    );
    assert_eq!(
        storage_access(naga::StorageAccess::STORE).unwrap(),
        StorageTextureAccess::WriteOnly
    );
    assert_eq!(
        storage_access(naga::StorageAccess::LOAD | naga::StorageAccess::STORE).unwrap(),
        StorageTextureAccess::ReadWrite
    );
    assert_eq!(
        storage_access(naga::StorageAccess::ATOMIC).unwrap(),
        StorageTextureAccess::Atomic
    );
    assert!(storage_access(naga::StorageAccess::empty()).is_err());
    assert_eq!(
        naga_storage_format(wgpu::TextureFormat::Bgra8Unorm),
        Some(naga::StorageFormat::Bgra8Unorm)
    );
}
