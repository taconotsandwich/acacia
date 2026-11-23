use super::*;
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderAbi, ShaderAbiEntry, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId,
    ShaderStage, ShaderStages,
};
use acacia_rhi_wgpu::{WgpuBackendAbi, encode_wgpu_backend_abi};

pub(super) fn library(revision: u8) -> Arc<ShaderLibrary> {
    let mut packages = Vec::new();
    for (program, pbr, generation) in [
        ("pbr_gbuffer", true, 1),
        ("unlit_forward", false, 2),
        ("pbr_a", true, revision),
        ("pbr_b", true, 4),
        ("unlit_a", false, revision + 1),
        ("unlit_b", false, 5),
    ] {
        // These fixture programs have identical entry interfaces in each variant.
        // They deliberately don't depend on the held surface composition/bake.
        for defines in [
            vec![],
            vec!["LOD_CROSSFADE"],
            vec!["HAS_SSR"],
            vec!["HAS_SSR", "LOD_CROSSFADE"],
            vec!["HAS_COOKIES"],
            vec!["HAS_COOKIES", "LOD_CROSSFADE"],
            vec!["HAS_COOKIES", "HAS_SSR"],
            vec!["HAS_COOKIES", "HAS_SSR", "LOD_CROSSFADE"],
            vec!["GPU_DRIVEN_INSTANCING"],
            vec!["GPU_DRIVEN_INSTANCING", "BINDLESS"],
        ] {
            packages.push((
                acacia_shader::VariantKey::new(program, defines.into_iter().map(str::to_owned).collect()),
                package(pbr, generation),
            ));
        }
    }
    Arc::new(ShaderLibrary::from_packages(packages).unwrap())
}

fn package(pbr: bool, generation: u8) -> acacia_gpu::ShaderArtifactPackage {
    let mut source = format!("const tint = {}.0 / 255.0;\n", generation);
    source.push_str(
        r#"
@vertex fn vs_main(@location(0) p: vec3<f32>) -> @builtin(position) vec4<f32> {
    return vec4<f32>(p, 1.0);
}
@vertex fn vs_media(@location(0) p: vec3<f32>) -> @builtin(position) vec4<f32> {
    return vec4<f32>(p, 1.0);
}
"#,
    );
    if pbr {
        source.push_str(
            r#"
struct GBuffer {
    @location(0) albedo: vec4<u32>,
    @location(1) normal: vec4<u32>,
    @location(2) mr: vec2<u32>,
    @location(3) emission: vec4<f32>,
    @location(4) model: vec4<u32>,
}
@fragment fn fs_main() -> GBuffer {
    return GBuffer(vec4<u32>(0), vec4<u32>(0), vec2<u32>(0), vec4<f32>(tint), vec4<u32>(0));
}
struct DepthNormal {
    @location(0) normal: vec4<u32>,
    @location(1) mr: vec2<u32>,
}
@fragment fn fs_depth_normal() -> DepthNormal {
    return DepthNormal(vec4<u32>(0), vec2<u32>(0));
}
@fragment fn fs_forward_main() -> @location(0) vec4<f32> { return vec4<f32>(tint); }
@fragment fn fs_transmissive() -> @location(0) vec4<f32> { return vec4<f32>(tint); }
"#,
        );
    } else {
        source.push_str("@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(tint); }");
    }
    let entry_names = if pbr {
        vec![
            "vs_main",
            "vs_media",
            "fs_main",
            "fs_depth_normal",
            "fs_forward_main",
            "fs_transmissive",
        ]
    } else {
        vec!["vs_main", "vs_media", "fs_main"]
    };
    let entries: Vec<_> = entry_names
        .into_iter()
        .enumerate()
        .map(|(index, name)| acacia_gpu::ShaderEntryPoint {
            id: ShaderEntryPointId::new(93, index as u64 + 1).unwrap(),
            name: name.to_owned(),
            stage: if name.starts_with("vs_") {
                ShaderStage::Vertex
            } else {
                ShaderStage::Fragment
            },
        })
        .collect();
    let digest = [generation; 32];
    let abi = WgpuBackendAbi {
        shader: ShaderAbi {
            interface_digest: digest,
            entry_points: entries
                .iter()
                .map(|entry| ShaderAbiEntry {
                    id: entry.id,
                    stage: entry.stage,
                    emitted_symbol: entry.name.clone(),
                    extension: (),
                })
                .collect(),
        },
        overrides: Vec::new(),
        immediate_data_size: 0,
        immediate_stages: ShaderStages::empty(),
    };
    acacia_gpu::ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: Some("surface program fixture".into()),
            package_digest: digest,
            artifact_digest: digest,
            interface_digest: digest,
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::WGPU_WGSL,
                payload: source.into_bytes().into(),
                backend_abi: encode_wgpu_backend_abi(&abi).unwrap().into(),
            },
        }],
        entries,
        Vec::new(),
    )
    .unwrap()
}
