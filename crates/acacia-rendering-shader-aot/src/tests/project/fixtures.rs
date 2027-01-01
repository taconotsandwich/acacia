use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::AssetId;
use acacia_render::material::{
    MATERIAL_INSTANCE_SCHEMA, MATERIAL_SHADER_SCHEMA, MaterialInstanceDescriptor, MaterialShaderDescriptor,
};
use acacia_shader::VariantKey;
use acacia_shader_aot::SURFACE_SHADER_IMPORT;
use sha2::{Digest, Sha256};

use crate::{
    CompiledAssetOutput, PreviousCompiledMaterial, PreviousCompiledShader, PreviousFailedInput,
    PreviousProjectMaterialState, ProjectMaterialCompileOutput, ProjectMaterialInput, ProjectShaderInput,
};

pub(super) struct TempCacheDir {
    path: PathBuf,
}

impl TempCacheDir {
    pub(super) fn new(label: &str) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("acacia-project-mat-cache-{label}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempCacheDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(super) fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub(super) fn shader_input(asset_id: AssetId, virtual_path: &str, source: impl Into<String>) -> ProjectShaderInput {
    let source = source.into();
    let source_sha256 = sha256(source.as_bytes());
    ProjectShaderInput {
        asset_id,
        virtual_path: virtual_path.to_string(),
        source_sha256,
        source,
    }
}

pub(super) fn material_shader_input(
    asset_id: AssetId,
    virtual_path: &str,
    descriptor: &MaterialShaderDescriptor,
) -> ProjectMaterialInput {
    let value = acacia_binary::to_value(descriptor).unwrap();
    let raw_bytes = acacia_binary::binary_value::encode(&value).unwrap();
    ProjectMaterialInput {
        asset_id,
        virtual_path: virtual_path.to_string(),
        raw_sha256: sha256(&raw_bytes),
        raw_bytes,
    }
}

pub(super) fn material_instance_input(
    asset_id: AssetId,
    virtual_path: &str,
    descriptor: &MaterialInstanceDescriptor,
) -> ProjectMaterialInput {
    let value = acacia_binary::to_value(descriptor).unwrap();
    let raw_bytes = acacia_binary::binary_value::encode(&value).unwrap();
    ProjectMaterialInput {
        asset_id,
        virtual_path: virtual_path.to_string(),
        raw_sha256: sha256(&raw_bytes),
        raw_bytes,
    }
}

pub(super) fn common_helper_wgsl(scale: &str) -> String {
    format!("fn tint_scale(color: vec4<f32>) -> vec4<f32> {{ return color * {scale}; }}\n")
}

pub(super) fn importing_surface_wgsl(import_path: &str, field_name: &str) -> String {
    format!(
        r#"#import "{SURFACE_SHADER_IMPORT}"
#import "{import_path}"

@vertex
fn vs_main(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    return acacia_surface_vertex(input, instance_index);
}}

@fragment
fn fs_main(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    let texel = textureSample(albedo_texture, main_sampler, input.uv);
    return tint_scale(texel * material.{field_name} * material.intensity);
}}
"#
    )
}

pub(super) fn standalone_surface_wgsl() -> String {
    format!(
        r#"#import "{SURFACE_SHADER_IMPORT}"

@vertex
fn vs_main(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    return acacia_surface_vertex(input, instance_index);
}}

@fragment
fn fs_main(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    return input.color * material.tint;
}}
"#
    )
}

/// A surface that reads no material input, so that it needs no material shader.
pub(super) fn plain_surface_wgsl(import_path: Option<&str>) -> String {
    let (import, color) = match import_path {
        Some(path) => (format!("#import \"{path}\"\n"), "tint_scale(input.color)"),
        None => (String::new(), "input.color"),
    };
    format!(
        r#"#import "{SURFACE_SHADER_IMPORT}"
{import}
@vertex
fn vs_main(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    return acacia_surface_vertex(input, instance_index);
}}

@fragment
fn fs_main(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    return {color};
}}
"#
    )
}

pub(super) fn compute_wgsl() -> String {
    "@compute @workgroup_size(4, 1, 1)\nfn main(@builtin(global_invocation_id) id: vec3<u32>) {\n    _ = id;\n}\n"
        .to_string()
}

pub(super) fn surface_material_shader_descriptor(wgsl_id: AssetId, color_prop_name: &str) -> MaterialShaderDescriptor {
    serde_json::from_value(serde_json::json!({
        "schema": MATERIAL_SHADER_SCHEMA,
        "shader": wgsl_id,
        "properties": [
            {
                "kind": "color",
                "name": color_prop_name,
                "default": {"color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}
            },
            {
                "kind": "float",
                "name": "intensity",
                "default": {"float": 1.0}
            },
            {
                "kind": "texture",
                "name": "albedo_texture",
                "sampler": "main_sampler",
                "color_space": "srgb",
                "default": {"asset": "00000000-0000-0000-0000-000000000000"}
            }
        ],
        "samplers": [{ "name": "main_sampler", "state": {} }],
        "passes": [{
            "name": "surface",
            "vertex_entry": "vs_main",
            "fragment_entry": "fs_main"
        }]
    }))
    .unwrap()
}

pub(super) fn standalone_material_shader_descriptor(wgsl_id: AssetId) -> MaterialShaderDescriptor {
    serde_json::from_value(serde_json::json!({
        "schema": MATERIAL_SHADER_SCHEMA,
        "shader": wgsl_id,
        "properties": [{
            "kind": "color",
            "name": "tint",
            "default": {"color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}
        }],
        "samplers": [],
        "passes": [{
            "name": "surface",
            "vertex_entry": "vs_main",
            "fragment_entry": "fs_main"
        }]
    }))
    .unwrap()
}

pub(super) fn surface_material_instance_descriptor(
    material_shader_id: AssetId,
    color_prop_name: &str,
    intensity: f64,
    texture_id: AssetId,
) -> MaterialInstanceDescriptor {
    serde_json::from_value(serde_json::json!({
        "schema": MATERIAL_INSTANCE_SCHEMA,
        "shader": material_shader_id,
        "properties": {
            color_prop_name: {"color": {"r": 0.25, "g": 0.5, "b": 0.75, "a": 1.0}},
            "intensity": {"float": intensity},
            "albedo_texture": {"asset": texture_id}
        }
    }))
    .unwrap()
}

pub(super) fn standalone_material_instance_descriptor(material_shader_id: AssetId) -> MaterialInstanceDescriptor {
    serde_json::from_value(serde_json::json!({
        "schema": MATERIAL_INSTANCE_SCHEMA,
        "shader": material_shader_id,
        "properties": {
            "tint": {"color": {"r": 0.1, "g": 0.2, "b": 0.3, "a": 1.0}}
        }
    }))
    .unwrap()
}

pub(super) fn collect_cache_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_cache_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "bin") {
            out.push(path);
        }
    }
    out.sort();
}

pub(super) fn build_previous_from_output(
    output: &ProjectMaterialCompileOutput,
    shader_ids: &[AssetId],
    material_shader_ids: &[AssetId],
    material_instance_ids: &[AssetId],
) -> PreviousProjectMaterialState {
    let mut previous = PreviousProjectMaterialState::default();
    for &id in shader_ids {
        match output.outputs.get(&id) {
            Some(CompiledAssetOutput::Ready {
                bytes, input_sha256, ..
            }) => {
                let key = VariantKey::new(format!("project://{id}"), Default::default());
                let packages: BTreeMap<_, _> = output
                    .shader_library
                    .iter()
                    .filter(|(variant, _)| variant.shader == key.shader)
                    .map(|(variant, package)| (variant.clone(), package.clone()))
                    .collect();
                let interface_digest = packages
                    .get(&key)
                    .and_then(|package| package.artifacts().first())
                    .map_or([0; 32], |desc| desc.interface_digest);
                previous.shaders.insert(
                    id,
                    PreviousCompiledShader {
                        asset_id: id,
                        input_sha256: *input_sha256,
                        interface_digest,
                        shader_bytes: bytes.clone(),
                        packages,
                    },
                );
            }
            Some(CompiledAssetOutput::Failed {
                source_path,
                message,
                input_sha256,
                ..
            }) => {
                previous.failed_inputs.insert(
                    id,
                    PreviousFailedInput {
                        input_sha256: *input_sha256,
                        source_path: source_path.clone(),
                        message: message.clone(),
                    },
                );
            }
            _ => {}
        }
    }
    for &id in material_shader_ids {
        match output.outputs.get(&id) {
            Some(CompiledAssetOutput::Ready {
                bytes,
                dependencies,
                input_sha256,
            }) => {
                previous.material_shaders.insert(
                    id,
                    PreviousCompiledMaterial {
                        asset_id: id,
                        input_sha256: *input_sha256,
                        compiled_bytes: bytes.clone(),
                        dependencies: dependencies.clone(),
                    },
                );
            }
            Some(CompiledAssetOutput::Failed {
                source_path,
                message,
                input_sha256,
                ..
            }) => {
                previous.failed_inputs.insert(
                    id,
                    PreviousFailedInput {
                        input_sha256: *input_sha256,
                        source_path: source_path.clone(),
                        message: message.clone(),
                    },
                );
            }
            _ => {}
        }
    }
    for &id in material_instance_ids {
        match output.outputs.get(&id) {
            Some(CompiledAssetOutput::Ready {
                bytes,
                dependencies,
                input_sha256,
            }) => {
                previous.material_instances.insert(
                    id,
                    PreviousCompiledMaterial {
                        asset_id: id,
                        input_sha256: *input_sha256,
                        compiled_bytes: bytes.clone(),
                        dependencies: dependencies.clone(),
                    },
                );
            }
            Some(CompiledAssetOutput::Failed {
                source_path,
                message,
                input_sha256,
                ..
            }) => {
                previous.failed_inputs.insert(
                    id,
                    PreviousFailedInput {
                        input_sha256: *input_sha256,
                        source_path: source_path.clone(),
                        message: message.clone(),
                    },
                );
            }
            _ => {}
        }
    }
    previous
}
