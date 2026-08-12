use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderAbi, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor,
    ShaderEntryPointId, ShaderStage,
};

use crate::{encode_ash_backend_abi, AshBackendAbi, VulkanEntryPointExtension, VulkanTarget};

use super::SPIRV_MAGIC;

pub(crate) fn test_compute_shader_descriptor() -> ShaderDescriptor {
    let abi = AshBackendAbi {
        target: target(),
        shader: ShaderAbi {
            interface_digest: [3; 32],
            entry_points: vec![ShaderAbiEntry {
                id: ShaderEntryPointId::new(1, 1).unwrap(),
                stage: ShaderStage::Compute,
                emitted_symbol: "main".to_string(),
                extension: VulkanEntryPointExtension {
                    workgroup_size: Some([1, 1, 1]),
                    ..empty_extension()
                },
            }],
        },
    };
    let words = [
        SPIRV_MAGIC,
        0x0001_0300,
        0,
        5,
        0,
        0x0002_0011,
        1,
        0x0003_000e,
        0,
        1,
        0x0005_000f,
        5,
        3,
        0x6e69_616d,
        0,
        0x0006_0010,
        3,
        17,
        1,
        1,
        1,
        0x0002_0013,
        1,
        0x0003_0021,
        2,
        1,
        0x0005_0036,
        1,
        3,
        0,
        2,
        0x0002_00f8,
        4,
        0x0001_00fd,
        0x0001_0038,
    ];
    descriptor(&abi, [1; 32], [2; 32], [3; 32], &words)
}

pub(crate) fn test_render_shader_descriptor() -> ShaderDescriptor {
    let abi = AshBackendAbi {
        target: target(),
        shader: ShaderAbi {
            interface_digest: [6; 32],
            entry_points: vec![
                ShaderAbiEntry {
                    id: ShaderEntryPointId::new(1, 1).unwrap(),
                    stage: ShaderStage::Vertex,
                    emitted_symbol: "vs".to_string(),
                    extension: empty_extension(),
                },
                ShaderAbiEntry {
                    id: ShaderEntryPointId::new(1, 2).unwrap(),
                    stage: ShaderStage::Fragment,
                    emitted_symbol: "fs".to_string(),
                    extension: empty_extension(),
                },
            ],
        },
    };
    let words = [
        SPIRV_MAGIC,
        0x0001_0300,
        0,
        15,
        0,
        0x0002_0011,
        1,
        0x0003_000e,
        0,
        1,
        0x0005_000f,
        0,
        12,
        0x0000_7376,
        8,
        0x0005_000f,
        4,
        14,
        0x0000_7366,
        10,
        0x0003_0010,
        14,
        7,
        0x0004_0047,
        8,
        11,
        0,
        0x0004_0047,
        10,
        30,
        0,
        0x0002_0013,
        1,
        0x0003_0021,
        2,
        1,
        0x0003_0016,
        3,
        32,
        0x0004_0017,
        4,
        3,
        4,
        0x0004_0020,
        5,
        3,
        4,
        0x0004_002b,
        3,
        6,
        0,
        0x0004_002b,
        3,
        7,
        0x3f80_0000,
        0x0007_002c,
        4,
        9,
        6,
        6,
        6,
        7,
        0x0004_003b,
        5,
        8,
        3,
        0x0004_003b,
        5,
        10,
        3,
        0x0005_0036,
        1,
        12,
        0,
        2,
        0x0002_00f8,
        13,
        0x0003_003e,
        8,
        9,
        0x0001_00fd,
        0x0001_0038,
        0x0005_0036,
        1,
        14,
        0,
        2,
        0x0002_00f8,
        11,
        0x0003_003e,
        10,
        9,
        0x0001_00fd,
        0x0001_0038,
    ];
    descriptor(&abi, [4; 32], [5; 32], [6; 32], &words)
}

fn target() -> VulkanTarget {
    VulkanTarget {
        api_version: [1, 1, 0],
        spirv_version: [1, 3],
    }
}

fn empty_extension() -> VulkanEntryPointExtension {
    VulkanEntryPointExtension {
        workgroup_size: None,
        workgroup_memory_size: 0,
        push_constant_size: None,
        bindings: Vec::new(),
        sized_bindings: Vec::new(),
        buffer_binding_requirements: Vec::new(),
        baked_constants: Vec::new(),
    }
}

fn descriptor(
    abi: &AshBackendAbi,
    package_digest: [u8; 32],
    artifact_digest: [u8; 32],
    interface_digest: [u8; 32],
    words: &[u32],
) -> ShaderDescriptor {
    ShaderDescriptor {
        label: None,
        package_digest,
        artifact_digest,
        interface_digest,
        artifact: ShaderArtifact {
            backend: BackendId::VULKAN,
            format: ArtifactFormatId::SPIR_V,
            payload: words
                .iter()
                .copied()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>()
                .into(),
            backend_abi: encode_ash_backend_abi(abi).unwrap().into(),
        },
    }
}
