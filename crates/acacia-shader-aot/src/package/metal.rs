use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use acacia_rhi::{ShaderAbi, ShaderAbiEntry};
use acacia_rhi_metal::{
    MetalBackendAbi, MetalBindingMap, MetalBufferBindingRequirement, MetalEntryPointExtension, MetalSizedBinding,
    MetalTarget, MetalTargetEnvironment, MetalTargetPlatform, encode_metal_backend_abi,
};
use sha2::{Digest, Sha256};

use crate::emit::backends::{assign_msl_resource_slots, emit_msl};

use super::ShaderLibraryBuildError;
use super::metadata::{PreparedVariant, needs_array_length};

pub(super) struct MetalVariantArtifact {
    pub payload: Arc<[u8]>,
    pub backend_abi: Arc<[u8]>,
}

pub(super) fn compile_metal_variants(
    variants: &[PreparedVariant],
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<MetalVariantArtifact>, ShaderLibraryBuildError> {
    if variants.is_empty() {
        return Ok(Vec::new());
    }
    acacia_process_supervisor::check_cancellation("compile Metal shader", deadline, should_cancel)?;
    if !cfg!(target_os = "macos") {
        return Err(ShaderLibraryBuildError::new(
            "Metal shader compilation requires macOS with xcrun",
        ));
    }
    if variants.iter().any(|variant| !variant.overrides.is_empty()) {
        return Err(
            "direct Metal packages require every pipeline override to be expanded into a build-time shader variant"
                .to_string()
                .into(),
        );
    }

    let temporary = tempfile::tempdir().map_err(|error| format!("failed to create Metal build directory: {error}"))?;
    let mut air_paths = Vec::with_capacity(variants.len());
    let mut encoded_abis = Vec::with_capacity(variants.len());
    for (index, variant) in variants.iter().enumerate() {
        let source_path = temporary.path().join(format!("variant-{index}.metal"));
        let air_path = temporary.path().join(format!("variant-{index}.air"));
        let (source, abi) = emit_variant(variant).map_err(|error| error.to_string())?;
        std::fs::write(&source_path, source).map_err(|error| format!("failed to stage Metal source: {error}"))?;
        compile_air(
            &mut Command::new("xcrun"),
            &source_path,
            &air_path,
            deadline,
            should_cancel,
        )?;
        air_paths.push(air_path);
        encoded_abis.push(
            encode_metal_backend_abi(&abi).map_err(|error| format!("failed to encode Metal backend ABI: {error}"))?,
        );
    }

    let library_path = temporary.path().join("acacia.metallib");
    link_metallib(
        &mut Command::new("xcrun"),
        &air_paths,
        &library_path,
        deadline,
        should_cancel,
    )?;
    let payload: Arc<[u8]> = std::fs::read(&library_path)
        .map_err(|error| format!("failed to read linked Metal library: {error}"))?
        .into();
    if payload.is_empty() {
        return Err("Metal compiler produced an empty metallib".to_string().into());
    }
    Ok(encoded_abis
        .into_iter()
        .map(|backend_abi| MetalVariantArtifact {
            payload: Arc::clone(&payload),
            backend_abi: backend_abi.into(),
        })
        .collect())
}

/// Why emitting MSL and Metal ABI metadata for a prepared variant failed.
#[derive(Debug)]
pub enum MetalEmitError {
    BufferSlotExhausted,
    EmitMsl(Box<naga::back::msl::Error>),
    EntryPointEmit {
        entry: String,
        source: Box<naga::back::msl::EntryPointError>,
    },
    UnsupportedStage {
        stage: naga::ShaderStage,
    },
    EntryPointCountChanged {
        shader: String,
    },
    UnboundSizedArray {
        shader: String,
    },
    OmittedBinding {
        group: u32,
        binding: u32,
    },
    InlineSamplerUnsupported,
    ExternalTextureUnsupported,
    ThreadgroupAllocationOverflow,
    ThreadgroupTotalOverflow,
}

impl std::fmt::Display for MetalEmitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BufferSlotExhausted => f.write_str("buffer slot space exhausted"),
            Self::EmitMsl(source) => std::fmt::Display::fmt(source, f),
            Self::EntryPointEmit { entry, source } => write!(f, "entry point '{entry}': {source}"),
            Self::UnsupportedStage { stage } => write!(
                f,
                "unsupported entry point stage {stage:?}: the engine corpus never authors this stage"
            ),
            Self::EntryPointCountChanged { shader } => {
                write!(f, "Metal emission for '{shader}' changed the entry point count")
            }
            Self::UnboundSizedArray { shader } => {
                write!(f, "Metal emission for '{shader}' sizes an unbound array")
            }
            Self::OmittedBinding { group, binding } => {
                write!(f, "Metal emission omitted @group({group}) @binding({binding})")
            }
            Self::InlineSamplerUnsupported => f.write_str("engine shaders do not use inline Metal samplers"),
            Self::ExternalTextureUnsupported => f.write_str("engine shaders do not use external Metal textures"),
            Self::ThreadgroupAllocationOverflow => f.write_str("Metal threadgroup allocation size overflows u32"),
            Self::ThreadgroupTotalOverflow => f.write_str("Metal threadgroup allocation total overflows u32"),
        }
    }
}

impl std::error::Error for MetalEmitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EmitMsl(source) => Some(source.as_ref()),
            Self::EntryPointEmit { source, .. } => Some(source.as_ref()),
            Self::BufferSlotExhausted
            | Self::UnsupportedStage { .. }
            | Self::EntryPointCountChanged { .. }
            | Self::UnboundSizedArray { .. }
            | Self::OmittedBinding { .. }
            | Self::InlineSamplerUnsupported
            | Self::ExternalTextureUnsupported
            | Self::ThreadgroupAllocationOverflow
            | Self::ThreadgroupTotalOverflow => None,
        }
    }
}

impl From<naga::back::msl::Error> for MetalEmitError {
    fn from(source: naga::back::msl::Error) -> Self {
        Self::EmitMsl(Box::new(source))
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn emit_variant(variant: &PreparedVariant) -> Result<(Vec<u8>, MetalBackendAbi), MetalEmitError> {
    emit_variant_inner(variant)
}

#[cfg(not(any(test, feature = "test-support")))]
fn emit_variant(variant: &PreparedVariant) -> Result<(Vec<u8>, MetalBackendAbi), MetalEmitError> {
    emit_variant_inner(variant)
}

fn emit_variant_inner(variant: &PreparedVariant) -> Result<(Vec<u8>, MetalBackendAbi), MetalEmitError> {
    let mut module = variant.module.clone();
    let symbol_prefix = format!("ac_{:016x}_", variant.entries[0].id.namespace());
    for (_, function) in module.functions.iter_mut() {
        prefix_name(&mut function.name, &symbol_prefix);
    }
    for (_, constant) in module.constants.iter_mut() {
        prefix_name(&mut constant.name, &symbol_prefix);
    }
    for (_, global) in module.global_variables.iter_mut() {
        prefix_name(&mut global.name, &symbol_prefix);
    }
    for (entry, logical) in module.entry_points.iter_mut().zip(&variant.entries) {
        entry.name = format!("ac_{:016x}_{:016x}", logical.id.namespace(), logical.id.local());
    }
    let resources = assign_msl_resource_slots(&module)?;
    let (source, emitted_entries) = emit_msl(&module, &variant.info)?;
    let source = namespace_generated_symbols(&source, &symbol_prefix);
    if emitted_entries.len() != variant.entries.len() {
        return Err(MetalEmitError::EntryPointCountChanged {
            shader: variant.key.shader.clone(),
        });
    }

    // naga declares one `_mslBufferSizes` struct for the whole translation
    // unit, a member per runtime-sized global in module order, and passes
    // it whole to every entry point that reads an array length. The sizes
    // such an entry point receives must fill that struct, members for the
    // arrays only other entry points bind included.
    let buffer_size_members = module
        .global_variables
        .iter()
        .filter(|(_, global)| needs_array_length(global.ty, &module.types))
        .map(|(_, global)| {
            global
                .binding
                .map(|binding| MetalSizedBinding {
                    group: binding.group,
                    binding: binding.binding,
                })
                .ok_or_else(|| MetalEmitError::UnboundSizedArray {
                    shader: variant.key.shader.clone(),
                })
        })
        .collect::<Result<Vec<_>, _>>()?;

    let mut entry_points = Vec::with_capacity(variant.entries.len());
    for (index, logical) in variant.entries.iter().enumerate() {
        let emitted = &emitted_entries[index];
        let metadata = &variant.entry_metadata[index];
        let mut bindings = Vec::with_capacity(metadata.used_bindings.len());
        for binding in &metadata.used_bindings {
            let target = resources.resources.get(binding).ok_or(MetalEmitError::OmittedBinding {
                group: binding.group,
                binding: binding.binding,
            })?;
            let sampler = match target.sampler {
                Some(naga::back::msl::BindSamplerTarget::Resource(slot)) => Some(u16::from(slot)),
                Some(naga::back::msl::BindSamplerTarget::Inline(_)) => {
                    return Err(MetalEmitError::InlineSamplerUnsupported);
                }
                None => None,
            };
            if target.external_texture.is_some() {
                return Err(MetalEmitError::ExternalTextureUnsupported);
            }
            bindings.push(MetalBindingMap {
                group: binding.group,
                binding: binding.binding,
                buffer: target.buffer.map(u16::from),
                texture: target.texture.map(u16::from),
                sampler,
            });
        }
        bindings.sort_by_key(|binding| (binding.group, binding.binding));
        let sized_bindings = if metadata.sized_bindings.is_empty() {
            Vec::new()
        } else {
            buffer_size_members.clone()
        };
        let buffer_binding_requirements = metadata
            .buffer_binding_requirements
            .iter()
            .map(|requirement| MetalBufferBindingRequirement {
                group: requirement.binding.group,
                binding: requirement.binding.binding,
                minimum_size: requirement.minimum_size,
            })
            .collect();
        let threadgroup_memory_lengths = threadgroup_allocations(&module, &variant.info, index)?;
        let workgroup_memory_size = threadgroup_memory_lengths
            .iter()
            .try_fold(0u32, |total, length| total.checked_add(*length))
            .ok_or(MetalEmitError::ThreadgroupTotalOverflow)?;
        entry_points.push(ShaderAbiEntry {
            id: logical.id,
            stage: logical.stage,
            emitted_symbol: emitted.emitted_name.clone(),
            extension: MetalEntryPointExtension {
                logical_entry_point: logical.name.clone(),
                workgroup_size: metadata.workgroup_size,
                workgroup_memory_size,
                threadgroup_memory_lengths,
                immediate_data_size: metadata.uses_immediate.then_some(variant.immediate_data_size),
                sizes_buffer_slot: (!sized_bindings.is_empty())
                    .then_some(resources.sizes_buffer)
                    .flatten()
                    .map(u16::from),
                immediates_buffer_slot: metadata
                    .uses_immediate
                    .then_some(resources.immediates_buffer)
                    .flatten()
                    .map(u16::from),
                bindings,
                sized_bindings,
                buffer_binding_requirements,
                function_constant_ids: Vec::new(),
                baked_constants: Vec::new(),
            },
        });
    }
    entry_points.sort_by_key(|entry| entry.id);
    Ok((
        source,
        MetalBackendAbi {
            target: MetalTarget {
                platform: MetalTargetPlatform::MacOs,
                environment: MetalTargetEnvironment::Native,
                minimum_os_version: [12, 0, 0],
            },
            shader: ShaderAbi {
                interface_digest: variant.interface_digest,
                entry_points,
            },
        },
    ))
}

fn threadgroup_allocations(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    entry_index: usize,
) -> Result<Vec<u32>, MetalEmitError> {
    let entry_info = info.get_entry_point(entry_index);
    // Naga passes used workgroup globals as kernel arguments in module
    // order. Metal assigns their implicit threadgroup indices in that order.
    module
        .global_variables
        .iter()
        .filter(|(handle, global)| global.space == naga::AddressSpace::WorkGroup && !entry_info[*handle].is_empty())
        .map(|(_, global)| {
            let size = module.types[global.ty].inner.size(module.to_ctx());
            // Native threadgroup allocation lengths must be multiples of 16.
            size.checked_add(15)
                .map(|aligned| aligned & !15)
                .ok_or(MetalEmitError::ThreadgroupAllocationOverflow)
        })
        .collect()
}

fn namespace_generated_symbols(source: &[u8], prefix: &str) -> Vec<u8> {
    let mut output = Vec::with_capacity(source.len());
    let mut cursor = 0;
    while cursor < source.len() {
        if is_identifier_byte(source[cursor]) {
            let start = cursor;
            cursor += 1;
            while cursor < source.len() && is_identifier_byte(source[cursor]) {
                cursor += 1;
            }
            let identifier = &source[start..cursor];
            if identifier.starts_with(b"naga_") {
                output.extend_from_slice(prefix.as_bytes());
            }
            output.extend_from_slice(identifier);
        } else {
            output.push(source[cursor]);
            cursor += 1;
        }
    }
    output
}

const fn is_identifier_byte(value: u8) -> bool {
    value == b'_' || value.is_ascii_alphanumeric()
}

fn prefix_name(name: &mut Option<String>, prefix: &str) {
    if let Some(value) = name {
        value.insert_str(0, prefix);
    }
}

/// Fingerprint of the host Metal toolchain (`xcrun --sdk macosx --find metal`
/// and `xcrun --sdk macosx metal --version`), cached once per process.
///
/// Fails on non-macOS hosts naming Metal and `xcrun`.
pub fn metal_toolchain_fingerprint() -> Result<[u8; 32], ShaderLibraryBuildError> {
    if !cfg!(target_os = "macos") {
        return Err(ShaderLibraryBuildError::new(
            "Metal shader compilation requires macOS with xcrun",
        ));
    }
    static FINGERPRINT: OnceLock<Result<[u8; 32], ShaderLibraryBuildError>> = OnceLock::new();
    FINGERPRINT
        .get_or_init(|| {
            let mut find = Command::new("xcrun");
            find.args(["--sdk", "macosx", "--find", "metal"]);
            let mut version = Command::new("xcrun");
            version.args(["--sdk", "macosx", "metal", "--version"]);
            probe_metal_toolchain_fingerprint(&mut find, &mut version)
        })
        .clone()
}

fn probe_metal_toolchain_fingerprint(
    find_command: &mut Command,
    version_command: &mut Command,
) -> Result<[u8; 32], ShaderLibraryBuildError> {
    let find_output =
        acacia_process_supervisor::run_captured(find_command, "locate Metal toolchain via xcrun", None, &|| false)?;
    require_success("xcrun --find metal", &find_output)?;
    let version_output = acacia_process_supervisor::run_captured(
        version_command,
        "query Metal toolchain version via xcrun",
        None,
        &|| false,
    )?;
    require_success("xcrun metal --version", &version_output)?;

    let mut hasher = Sha256::new();
    crate::sha256_hash_field(&mut hasher, b"acacia-metal-toolchain-fingerprint-v1");
    crate::sha256_hash_field(&mut hasher, &find_output.stdout);
    crate::sha256_hash_field(&mut hasher, &version_output.stdout);
    crate::sha256_hash_field(&mut hasher, &version_output.stderr);
    Ok(hasher.finalize().into())
}

fn compile_air(
    command: &mut Command,
    source: &Path,
    output: &Path,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), ShaderLibraryBuildError> {
    command
        .arg("--sdk")
        .arg("macosx")
        .arg("metal")
        .arg("-c")
        .arg("-std=macos-metal2.4")
        .arg("-mmacosx-version-min=12.0")
        .arg(source)
        .arg("-o")
        .arg(output);
    let result = acacia_process_supervisor::run_captured(command, "compile Metal shader", deadline, should_cancel)?;
    require_success("Metal compiler", &result).map_err(Into::into)
}

fn link_metallib(
    command: &mut Command,
    inputs: &[PathBuf],
    output: &Path,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), ShaderLibraryBuildError> {
    command.arg("--sdk").arg("macosx").arg("metallib");
    for input in inputs {
        command.arg(input);
    }
    command.arg("-o").arg(output);
    let result =
        acacia_process_supervisor::run_captured(command, "link Metal shader library", deadline, should_cancel)?;
    require_success("metallib", &result).map_err(Into::into)
}

fn require_success(tool: &str, output: &Output) -> Result<(), String> {
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    Err(format!(
        "{tool} failed with {}:\n{}{}",
        output.status,
        stdout.trim(),
        stderr.trim()
    ))
}

#[cfg(all(test, unix))]
#[path = "../tests/package/metal_control.rs"]
mod control_tests;

#[cfg(test)]
#[path = "../tests/package/metal_abi.rs"]
mod abi_tests;
