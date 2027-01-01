//! Project `MaterialShader` and `MaterialInstance` caching, compilation,
//! dependency extraction, and digest-compatible last-good preservation.

use std::collections::{BTreeSet, HashMap};

use acacia_core::AssetId;
use acacia_render::material::{MaterialInstance, MaterialInstanceDescriptor, MaterialShader, MaterialShaderDescriptor};
use acacia_shader_aot::{ShaderLibraryBuildError, compiler_fingerprint, project_shader_abi_digest, sha256_hash_field};
use sha2::{Digest, Sha256};

use crate::declared_inputs::material_inputs;
use crate::material_shader;
use crate::surfaces::{compiled_abi_digest, material_abi_digest};

use super::cache::{
    decode_compiled_material_instance, decode_compiled_material_shader, encode_compiled_material_instance,
    encode_compiled_material_shader, load_material_instance_unit, load_material_shader_unit,
    material_compiler_fingerprint, material_instance_unit_key, material_shader_unit_key, save_material_instance_unit,
    save_material_shader_unit,
};
use super::shaders::{CompiledShadersStage, ShaderCompileState};
use super::{
    AssetFailure, CompiledAssetOutput, PreviousProjectMaterialState, ProjectMaterialCompileRequest,
    ProjectMaterialCompileStats, ProjectMaterialInput,
};

enum MaterialShaderCompileState {
    Ready {
        compiled: MaterialShader,
    },
    Failed {
        virtual_path: String,
        input_sha256: [u8; 32],
    },
}

pub(super) fn compile_project_material_assets(
    request: &ProjectMaterialCompileRequest<'_>,
    descriptors: &HashMap<AssetId, Result<MaterialShaderDescriptor, String>>,
    shaders_stage: &CompiledShadersStage,
    outputs: &mut HashMap<AssetId, CompiledAssetOutput>,
    failures: &mut Vec<AssetFailure>,
    stats: &mut ProjectMaterialCompileStats,
) -> Result<(), ShaderLibraryBuildError> {
    let abi_digest = project_shader_abi_digest();
    let compiler_fp = compiler_fingerprint();
    let mat_compiler_fp = material_compiler_fingerprint();

    let mut ordered_shaders: Vec<&ProjectMaterialInput> = request.material_shaders.iter().collect();
    ordered_shaders.sort_by_key(|input| input.asset_id.value());

    let mut material_shader_states = HashMap::new();
    let mut active_material_shaders = HashMap::new();

    for input in ordered_shaders {
        acacia_process_supervisor::check_cancellation(
            "compile project material shaders",
            request.deadline,
            request.should_cancel,
        )?;
        compile_one_material_shader(
            input,
            &descriptors[&input.asset_id],
            request,
            shaders_stage,
            compiler_fp,
            mat_compiler_fp,
            abi_digest,
            outputs,
            failures,
            stats,
            &mut material_shader_states,
            &mut active_material_shaders,
        )?;
    }

    let mut ordered_instances: Vec<&ProjectMaterialInput> = request.material_instances.iter().collect();
    ordered_instances.sort_by_key(|input| input.asset_id.value());

    for input in ordered_instances {
        acacia_process_supervisor::check_cancellation(
            "compile project material instances",
            request.deadline,
            request.should_cancel,
        )?;
        compile_one_material_instance(
            input,
            request,
            compiler_fp,
            mat_compiler_fp,
            &material_shader_states,
            &active_material_shaders,
            outputs,
            failures,
            stats,
        )?;
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn compile_one_material_shader(
    input: &ProjectMaterialInput,
    descriptor: &Result<MaterialShaderDescriptor, String>,
    request: &ProjectMaterialCompileRequest<'_>,
    shaders_stage: &CompiledShadersStage,
    compiler_fp: [u8; 32],
    mat_compiler_fp: [u8; 32],
    abi_digest: [u8; 32],
    outputs: &mut HashMap<AssetId, CompiledAssetOutput>,
    failures: &mut Vec<AssetFailure>,
    stats: &mut ProjectMaterialCompileStats,
    states: &mut HashMap<AssetId, MaterialShaderCompileState>,
    active_material_shaders: &mut HashMap<AssetId, MaterialShader>,
) -> Result<(), ShaderLibraryBuildError> {
    let descriptor = match descriptor {
        Ok(descriptor) => descriptor,
        Err(error) => {
            let input_sha256 = hash_decode_failure(
                b"acacia-material-shader-decode-err-v1",
                mat_compiler_fp,
                input.raw_sha256,
                &input.virtual_path,
            );
            let message = match unchanged_failure_message(request, input.asset_id, input_sha256) {
                Some(previous_message) => {
                    stats.skipped_unchanged_failures += 1;
                    previous_message
                }
                None => error.clone(),
            };
            record_material_shader_failure(
                input.asset_id,
                &input.virtual_path,
                message,
                input_sha256,
                request,
                &shaders_stage.active_interface_digests,
                outputs,
                failures,
                states,
                active_material_shaders,
            );
            return Ok(());
        }
    };

    let wgsl_id = descriptor.shader.id();
    let target_state = shaders_stage.states.get(&wgsl_id);
    let input_sha256 = hash_material_shader_input(
        compiler_fp,
        mat_compiler_fp,
        abi_digest,
        input.raw_sha256,
        &input.virtual_path,
        wgsl_id,
        target_state,
    );

    if let Some(previous_message) = unchanged_failure_message(request, input.asset_id, input_sha256) {
        stats.skipped_unchanged_failures += 1;
        record_material_shader_failure(
            input.asset_id,
            &input.virtual_path,
            previous_message,
            input_sha256,
            request,
            &shaders_stage.active_interface_digests,
            outputs,
            failures,
            states,
            active_material_shaders,
        );
        return Ok(());
    }

    if descriptor.shader.is_nil() {
        record_material_shader_failure(
            input.asset_id,
            &input.virtual_path,
            format!(
                "material shader '{}' ({}): material shader references a nil WGSL asset",
                input.virtual_path, input.asset_id
            ),
            input_sha256,
            request,
            &shaders_stage.active_interface_digests,
            outputs,
            failures,
            states,
            active_material_shaders,
        );
        return Ok(());
    }

    let inputs = match material_inputs(descriptor) {
        Ok(inputs) => inputs,
        Err(error) => {
            record_material_shader_failure(
                input.asset_id,
                &input.virtual_path,
                format!("material shader '{}' ({}): {error}", input.virtual_path, input.asset_id),
                input_sha256,
                request,
                &shaders_stage.active_interface_digests,
                outputs,
                failures,
                states,
                active_material_shaders,
            );
            return Ok(());
        }
    };

    let (program_digest, interface_digest, source) = match target_state {
        Some(ShaderCompileState::Ready {
            program_digest,
            interface_digest,
            source,
        }) => (*program_digest, *interface_digest, source),
        Some(ShaderCompileState::BuildOnly { .. }) => {
            record_material_shader_failure(
                input.asset_id,
                &input.virtual_path,
                format!(
                    "material shader '{}' ({}) references include-only WGSL asset {wgsl_id}",
                    input.virtual_path, input.asset_id
                ),
                input_sha256,
                request,
                &shaders_stage.active_interface_digests,
                outputs,
                failures,
                states,
                active_material_shaders,
            );
            return Ok(());
        }
        Some(ShaderCompileState::Failed { virtual_path, .. }) => {
            let path = &input.virtual_path;
            let id = input.asset_id;
            record_material_shader_failure(
                id,
                path,
                format!(
                    "material shader '{path}' ({id}) references WGSL shader '{virtual_path}' ({wgsl_id}) that failed"
                ),
                input_sha256,
                request,
                &shaders_stage.active_interface_digests,
                outputs,
                failures,
                states,
                active_material_shaders,
            );
            return Ok(());
        }
        None => {
            record_material_shader_failure(
                input.asset_id,
                &input.virtual_path,
                format!(
                    "material shader '{}' ({}) references WGSL asset {wgsl_id} that is not packed for this target",
                    input.virtual_path, input.asset_id
                ),
                input_sha256,
                request,
                &shaders_stage.active_interface_digests,
                outputs,
                failures,
                states,
                active_material_shaders,
            );
            return Ok(());
        }
    };

    let cache_key = material_shader_unit_key(&input.raw_bytes, program_digest);
    let material_abi = material_abi_digest(source.surface.as_ref());
    if let Some(cached) =
        load_material_shader_unit(request.cache_dir, cache_key, material_abi, interface_digest, wgsl_id)
    {
        stats.material_shader_cache_hits += 1;
        let dependencies = material_shader_dependencies(&cached.compiled);
        outputs.insert(
            input.asset_id,
            CompiledAssetOutput::Ready {
                bytes: cached.compiled_bytes,
                dependencies,
                input_sha256,
            },
        );
        active_material_shaders.insert(input.asset_id, cached.compiled.clone());
        states.insert(
            input.asset_id,
            MaterialShaderCompileState::Ready {
                compiled: cached.compiled,
            },
        );
        return Ok(());
    }

    match material_shader::compile(descriptor, source, &inputs, &shaders_stage.imports) {
        Ok(compiled) => {
            let compiled_bytes = encode_compiled_material_shader(&compiled).map_err(ShaderLibraryBuildError::Build)?;
            save_material_shader_unit(
                request.cache_dir,
                cache_key,
                compiled.descriptor_digest,
                &compiled_bytes,
            )
            .map_err(ShaderLibraryBuildError::Build)?;
            stats.material_shader_compiles += 1;
            let dependencies = material_shader_dependencies(&compiled);
            outputs.insert(
                input.asset_id,
                CompiledAssetOutput::Ready {
                    bytes: compiled_bytes,
                    dependencies,
                    input_sha256,
                },
            );
            active_material_shaders.insert(input.asset_id, compiled.clone());
            states.insert(input.asset_id, MaterialShaderCompileState::Ready { compiled });
        }
        Err(error) => {
            record_material_shader_failure(
                input.asset_id,
                &input.virtual_path,
                format!("material shader '{}' ({}): {error}", input.virtual_path, input.asset_id),
                input_sha256,
                request,
                &shaders_stage.active_interface_digests,
                outputs,
                failures,
                states,
                active_material_shaders,
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn compile_one_material_instance(
    input: &ProjectMaterialInput,
    request: &ProjectMaterialCompileRequest<'_>,
    compiler_fp: [u8; 32],
    mat_compiler_fp: [u8; 32],
    material_shader_states: &HashMap<AssetId, MaterialShaderCompileState>,
    active_material_shaders: &HashMap<AssetId, MaterialShader>,
    outputs: &mut HashMap<AssetId, CompiledAssetOutput>,
    failures: &mut Vec<AssetFailure>,
    stats: &mut ProjectMaterialCompileStats,
) -> Result<(), ShaderLibraryBuildError> {
    let descriptor = match decode_material_instance_descriptor(input.asset_id, &input.virtual_path, &input.raw_bytes) {
        Ok(descriptor) => descriptor,
        Err(error) => {
            let input_sha256 = hash_decode_failure(
                b"acacia-material-instance-decode-err-v1",
                mat_compiler_fp,
                input.raw_sha256,
                &input.virtual_path,
            );
            let message = match unchanged_failure_message(request, input.asset_id, input_sha256) {
                Some(previous_message) => {
                    stats.skipped_unchanged_failures += 1;
                    previous_message
                }
                None => error,
            };
            record_material_instance_failure(
                input.asset_id,
                &input.virtual_path,
                message,
                input_sha256,
                request,
                active_material_shaders,
                outputs,
                failures,
            );
            return Ok(());
        }
    };

    let shader_id = descriptor.shader.id();
    let target_state = material_shader_states.get(&shader_id);
    let input_sha256 = hash_material_instance_input(
        compiler_fp,
        mat_compiler_fp,
        input.raw_sha256,
        &input.virtual_path,
        shader_id,
        target_state,
    );

    if let Some(previous_message) = unchanged_failure_message(request, input.asset_id, input_sha256) {
        stats.skipped_unchanged_failures += 1;
        record_material_instance_failure(
            input.asset_id,
            &input.virtual_path,
            previous_message,
            input_sha256,
            request,
            active_material_shaders,
            outputs,
            failures,
        );
        return Ok(());
    }

    if descriptor.shader.is_nil() {
        record_material_instance_failure(
            input.asset_id,
            &input.virtual_path,
            format!(
                "material instance '{}' ({}): material instance references a nil material shader",
                input.virtual_path, input.asset_id
            ),
            input_sha256,
            request,
            active_material_shaders,
            outputs,
            failures,
        );
        return Ok(());
    }

    let shader = match target_state {
        Some(MaterialShaderCompileState::Ready { compiled }) => compiled,
        Some(MaterialShaderCompileState::Failed { virtual_path, .. }) => {
            let path = &input.virtual_path;
            let id = input.asset_id;
            record_material_instance_failure(
                id,
                path,
                format!(
                    "material instance '{path}' ({id}) references failed material shader '{virtual_path}' ({shader_id})"
                ),
                input_sha256,
                request,
                active_material_shaders,
                outputs,
                failures,
            );
            return Ok(());
        }
        None => {
            let path = &input.virtual_path;
            let id = input.asset_id;
            record_material_instance_failure(
                id,
                path,
                format!(
                    "material instance '{path}' ({id}) references material shader {shader_id} \
                     that is not packed for this target"
                ),
                input_sha256,
                request,
                active_material_shaders,
                outputs,
                failures,
            );
            return Ok(());
        }
    };

    let cache_key = material_instance_unit_key(&input.raw_bytes, shader.descriptor_digest);
    if let Some(cached) = load_material_instance_unit(request.cache_dir, cache_key, shader.descriptor_digest, shader_id)
    {
        stats.material_instance_cache_hits += 1;
        let dependencies = material_instance_dependencies(&cached.compiled);
        outputs.insert(
            input.asset_id,
            CompiledAssetOutput::Ready {
                bytes: cached.compiled_bytes,
                dependencies,
                input_sha256,
            },
        );
        return Ok(());
    }

    match crate::compile_material_instance_descriptor(&descriptor, shader_id, shader) {
        Ok(compiled) => {
            let compiled_bytes =
                encode_compiled_material_instance(&compiled).map_err(ShaderLibraryBuildError::Build)?;
            save_material_instance_unit(
                request.cache_dir,
                cache_key,
                acacia_render::engine::material_instance_value_digest(&compiled),
                &compiled_bytes,
            )
            .map_err(ShaderLibraryBuildError::Build)?;
            stats.material_instance_compiles += 1;
            let dependencies = material_instance_dependencies(&compiled);
            outputs.insert(
                input.asset_id,
                CompiledAssetOutput::Ready {
                    bytes: compiled_bytes,
                    dependencies,
                    input_sha256,
                },
            );
        }
        Err(error) => {
            record_material_instance_failure(
                input.asset_id,
                &input.virtual_path,
                format!(
                    "material instance '{}' ({}): {error}",
                    input.virtual_path, input.asset_id
                ),
                input_sha256,
                request,
                active_material_shaders,
                outputs,
                failures,
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn record_material_shader_failure(
    asset_id: AssetId,
    virtual_path: &str,
    message: String,
    input_sha256: [u8; 32],
    request: &ProjectMaterialCompileRequest<'_>,
    active_shaders: &HashMap<AssetId, [u8; 32]>,
    outputs: &mut HashMap<AssetId, CompiledAssetOutput>,
    failures: &mut Vec<AssetFailure>,
    states: &mut HashMap<AssetId, MaterialShaderCompileState>,
    active_material_shaders: &mut HashMap<AssetId, MaterialShader>,
) {
    let kept = if request.isolate_failures {
        try_keep_last_good_material_shader(asset_id, request, active_shaders)
    } else {
        None
    };
    let keep_last_good = kept.is_some();
    if let Some(last_good) = kept {
        active_material_shaders.insert(asset_id, last_good);
    }
    failures.push(AssetFailure {
        source_path: virtual_path.to_string(),
        message: message.clone(),
    });
    outputs.insert(
        asset_id,
        CompiledAssetOutput::Failed {
            source_path: virtual_path.to_string(),
            message,
            input_sha256,
            keep_last_good,
        },
    );
    states.insert(
        asset_id,
        MaterialShaderCompileState::Failed {
            virtual_path: virtual_path.to_string(),
            input_sha256,
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn record_material_instance_failure(
    asset_id: AssetId,
    virtual_path: &str,
    message: String,
    input_sha256: [u8; 32],
    request: &ProjectMaterialCompileRequest<'_>,
    active_material_shaders: &HashMap<AssetId, MaterialShader>,
    outputs: &mut HashMap<AssetId, CompiledAssetOutput>,
    failures: &mut Vec<AssetFailure>,
) {
    let keep_last_good = if request.isolate_failures {
        try_keep_last_good_material_instance(asset_id, request.previous, active_material_shaders)
    } else {
        false
    };
    failures.push(AssetFailure {
        source_path: virtual_path.to_string(),
        message: message.clone(),
    });
    outputs.insert(
        asset_id,
        CompiledAssetOutput::Failed {
            source_path: virtual_path.to_string(),
            message,
            input_sha256,
            keep_last_good,
        },
    );
}

fn try_keep_last_good_material_shader(
    asset_id: AssetId,
    request: &ProjectMaterialCompileRequest<'_>,
    active_shaders: &HashMap<AssetId, [u8; 32]>,
) -> Option<MaterialShader> {
    let prev = request.previous.material_shaders.get(&asset_id)?;
    let decoded = decode_compiled_material_shader(&prev.compiled_bytes).ok()?;
    let abi_digest = compiled_abi_digest(&decoded.render, request.surface_contracts.as_ref())?;
    if decoded.abi_digest != abi_digest || decoded.descriptor_digest == [0; 32] || decoded.interface_digest == [0; 32] {
        return None;
    }
    if active_shaders.get(&decoded.shader.id()) == Some(&decoded.interface_digest) {
        Some(decoded)
    } else {
        None
    }
}

fn try_keep_last_good_material_instance(
    asset_id: AssetId,
    previous: &PreviousProjectMaterialState,
    active_material_shaders: &HashMap<AssetId, MaterialShader>,
) -> bool {
    let Some(prev) = previous.material_instances.get(&asset_id) else {
        return false;
    };
    let Ok(decoded) = decode_compiled_material_instance(&prev.compiled_bytes) else {
        return false;
    };
    let value_digest = acacia_render::engine::material_instance_value_digest(&decoded);
    let shader_digest = acacia_render::engine::material_instance_shader_descriptor_digest(&decoded);
    if value_digest == [0; 32] || shader_digest == [0; 32] {
        return false;
    }
    active_material_shaders
        .get(&acacia_render::engine::material_instance_shader(&decoded).id())
        .is_some_and(|shader| shader.descriptor_digest == shader_digest)
}

pub(super) fn decode_material_shader_descriptors(
    inputs: &[ProjectMaterialInput],
) -> HashMap<AssetId, Result<MaterialShaderDescriptor, String>> {
    inputs
        .iter()
        .map(|input| {
            let descriptor = decode_material_shader_descriptor(input.asset_id, &input.virtual_path, &input.raw_bytes);
            (input.asset_id, descriptor)
        })
        .collect()
}

fn decode_material_shader_descriptor(
    id: AssetId,
    path: &str,
    bytes: &[u8],
) -> Result<MaterialShaderDescriptor, String> {
    let value = acacia_binary::binary_value::decode(bytes)
        .map_err(|error| format!("material shader '{path}' ({id}) failed to decode imported binary output: {error}"))?;
    acacia_binary::from_value(value).map_err(|error| format!("material shader '{path}' ({id}) is invalid: {error}"))
}

fn decode_material_instance_descriptor(
    id: AssetId,
    path: &str,
    bytes: &[u8],
) -> Result<MaterialInstanceDescriptor, String> {
    let value = acacia_binary::binary_value::decode(bytes).map_err(|error| {
        format!("material instance '{path}' ({id}) failed to decode imported binary output: {error}")
    })?;
    acacia_binary::from_value(value).map_err(|error| format!("material instance '{path}' ({id}) is invalid: {error}"))
}

fn material_shader_dependencies(shader: &MaterialShader) -> Vec<AssetId> {
    let mut ids = BTreeSet::new();
    if !shader.shader.is_nil() {
        ids.insert(shader.shader.id().value());
    }
    for property in &shader.properties {
        if let Some(default) = property.texture_default()
            && default != AssetId::NIL
        {
            ids.insert(default.value());
        }
    }
    ids.into_iter().map(AssetId::from_uuid).collect()
}

fn material_instance_dependencies(instance: &MaterialInstance) -> Vec<AssetId> {
    let mut ids = BTreeSet::new();
    let shader = acacia_render::engine::material_instance_shader(instance);
    if !shader.is_nil() {
        ids.insert(shader.id().value());
    }
    for texture in acacia_render::engine::material_instance_textures(instance) {
        if !texture.texture.is_nil() {
            ids.insert(texture.texture.id().value());
        }
    }
    ids.into_iter().map(AssetId::from_uuid).collect()
}

fn unchanged_failure_message(
    request: &ProjectMaterialCompileRequest<'_>,
    asset_id: AssetId,
    input_sha256: [u8; 32],
) -> Option<String> {
    if !request.isolate_failures {
        return None;
    }
    request
        .previous
        .failed_inputs
        .get(&asset_id)
        .filter(|previous| previous.input_sha256 == input_sha256)
        .map(|previous| previous.message.clone())
}

fn hash_decode_failure(tag: &[u8], mat_compiler_fp: [u8; 32], raw_sha256: [u8; 32], virtual_path: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, tag);
    sha256_hash_field(&mut hasher, &mat_compiler_fp);
    sha256_hash_field(&mut hasher, &raw_sha256);
    sha256_hash_field(&mut hasher, virtual_path.as_bytes());
    hasher.finalize().into()
}

fn hash_material_shader_input(
    compiler_fp: [u8; 32],
    mat_compiler_fp: [u8; 32],
    abi_digest: [u8; 32],
    raw_sha256: [u8; 32],
    virtual_path: &str,
    wgsl_id: AssetId,
    shader_state: Option<&ShaderCompileState>,
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-material-shader-effective-input-v1");
    sha256_hash_field(&mut hasher, &compiler_fp);
    sha256_hash_field(&mut hasher, &mat_compiler_fp);
    sha256_hash_field(&mut hasher, &abi_digest);
    sha256_hash_field(&mut hasher, &raw_sha256);
    sha256_hash_field(&mut hasher, virtual_path.as_bytes());
    sha256_hash_field(&mut hasher, acacia_core::engine::asset_id_as_bytes(&wgsl_id));
    match shader_state {
        Some(ShaderCompileState::Ready {
            program_digest,
            interface_digest,
            ..
        }) => {
            sha256_hash_field(&mut hasher, b"ready");
            sha256_hash_field(&mut hasher, program_digest);
            sha256_hash_field(&mut hasher, interface_digest);
        }
        Some(ShaderCompileState::BuildOnly { program_digest }) => {
            sha256_hash_field(&mut hasher, b"build-only");
            sha256_hash_field(&mut hasher, program_digest);
        }
        Some(ShaderCompileState::Failed { input_sha256, .. }) => {
            sha256_hash_field(&mut hasher, b"failed");
            sha256_hash_field(&mut hasher, input_sha256);
        }
        None => {
            sha256_hash_field(&mut hasher, b"missing");
        }
    }
    hasher.finalize().into()
}

fn hash_material_instance_input(
    compiler_fp: [u8; 32],
    mat_compiler_fp: [u8; 32],
    raw_sha256: [u8; 32],
    virtual_path: &str,
    shader_id: AssetId,
    material_shader_state: Option<&MaterialShaderCompileState>,
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    sha256_hash_field(&mut hasher, b"acacia-material-instance-effective-input-v1");
    sha256_hash_field(&mut hasher, &compiler_fp);
    sha256_hash_field(&mut hasher, &mat_compiler_fp);
    sha256_hash_field(&mut hasher, &raw_sha256);
    sha256_hash_field(&mut hasher, virtual_path.as_bytes());
    sha256_hash_field(&mut hasher, acacia_core::engine::asset_id_as_bytes(&shader_id));
    match material_shader_state {
        Some(MaterialShaderCompileState::Ready { compiled }) => {
            sha256_hash_field(&mut hasher, b"ready");
            sha256_hash_field(&mut hasher, &compiled.descriptor_digest);
        }
        Some(MaterialShaderCompileState::Failed { input_sha256, .. }) => {
            sha256_hash_field(&mut hasher, b"failed");
            sha256_hash_field(&mut hasher, input_sha256);
        }
        None => {
            sha256_hash_field(&mut hasher, b"missing");
        }
    }
    hasher.finalize().into()
}
