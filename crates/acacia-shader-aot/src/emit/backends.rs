//! Backend codegen for corpus emission: fixed naga options and the per-target
//! writers. The option choices mirror what wgpu's Metal and Vulkan HALs use
//! at their defaults; exact parity with wgpu internals is not a goal.

use acacia_rhi::ShaderStage;

use super::EmittedEntryPoint;

#[path = "vulkan_spirv.rs"]
mod vulkan_spirv;

use crate::package::metal::MetalEmitError;

const SPIRV_HEADER_WORDS: usize = 5;

#[derive(Debug)]
pub(crate) enum WgslParseValidateError {
    Parse {
        diagnostic: String,
        source: Box<naga::front::wgsl::ParseError>,
    },
    Validate {
        diagnostic: String,
        source: Box<naga::WithSpan<naga::valid::ValidationError>>,
    },
}

impl std::fmt::Display for WgslParseValidateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse { diagnostic, .. } | Self::Validate { diagnostic, .. } => f.write_str(diagnostic),
        }
    }
}

pub(crate) fn parse_and_validate(
    wgsl: &str,
) -> Result<(naga::Module, naga::valid::ModuleInfo), WgslParseValidateError> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|source| WgslParseValidateError::Parse {
        diagnostic: source.emit_to_string(wgsl),
        source: Box::new(source),
    })?;
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|source| WgslParseValidateError::Validate {
            diagnostic: source.emit_to_string(wgsl),
            source: Box::new(source),
        })?;
    Ok((module, info))
}

/// Resolve `override` declarations to their WGSL default values, exactly
/// like wgpu does at pipeline creation when the user supplies no constants.
/// Backends refuse modules with unresolved overrides, so this must run
/// before codegen; an override without a default is a real corpus finding.
pub(super) fn resolve_overrides<'a>(
    module: &'a naga::Module,
    info: &'a naga::valid::ModuleInfo,
) -> Result<
    (
        std::borrow::Cow<'a, naga::Module>,
        std::borrow::Cow<'a, naga::valid::ModuleInfo>,
    ),
    String,
> {
    naga::back::pipeline_constants::process_overrides(module, info, None, &naga::back::PipelineConstants::default())
        .map_err(|e| format!("override resolution: {e}"))
}

/// Bounds-check policies for MSL, matching wgpu's Metal HAL defaults: Metal
/// has no baseline robustness guarantee, so indexing, buffer accesses, and
/// image loads all get read-zero/skip-write checks (backed by the sizes
/// buffer). Binding-array bounds are a pipeline-layout fact that does not
/// exist at AOT time; their enforcement belongs to the backend.
fn msl_bounds_checks() -> naga::proc::BoundsCheckPolicies {
    naga::proc::BoundsCheckPolicies {
        index: naga::proc::BoundsCheckPolicy::ReadZeroSkipWrite,
        buffer: naga::proc::BoundsCheckPolicy::ReadZeroSkipWrite,
        image_load: naga::proc::BoundsCheckPolicy::ReadZeroSkipWrite,
        binding_array: naga::proc::BoundsCheckPolicy::Unchecked,
    }
}

/// Bounds-check policies for SPIR-V, matching wgpu's Vulkan HAL defaults when
/// robustBufferAccess2 is unavailable. Buffer accesses are restricted in the
/// shader because baseline robustBufferAccess does not cover every access
/// pattern. Binding arrays remain the backend's pipeline-layout responsibility.
fn spv_bounds_checks() -> naga::proc::BoundsCheckPolicies {
    naga::proc::BoundsCheckPolicies {
        index: naga::proc::BoundsCheckPolicy::ReadZeroSkipWrite,
        buffer: naga::proc::BoundsCheckPolicy::Restrict,
        image_load: naga::proc::BoundsCheckPolicy::ReadZeroSkipWrite,
        binding_array: naga::proc::BoundsCheckPolicy::Unchecked,
    }
}

pub(crate) fn emit_msl(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
) -> Result<(Vec<u8>, Vec<EmittedEntryPoint>), MetalEmitError> {
    use naga::back::msl;

    let resources = assign_msl_resource_slots(module)?;
    let mut per_entry_point_map = msl::EntryPointResourceMap::default();
    for ep in &module.entry_points {
        per_entry_point_map.insert(ep.name.clone(), resources.clone());
    }

    // MSL 2.4 (macOS 12 / iOS 15 floor): high enough for every atomic and
    // builtin the corpus uses without requiring Metal 3. Bindings come from
    // the deterministic per-class slot map above, so missing-binding fakery
    // stays off and gaps fail loudly.
    let options = msl::Options {
        lang_version: (2, 4),
        per_entry_point_map,
        inline_samplers: Vec::new(),
        spirv_cross_compatibility: false,
        fake_missing_bindings: false,
        bounds_check_policies: msl_bounds_checks(),
        zero_initialize_workgroup_memory: true,
        force_loop_bounding: true,
        task_dispatch_limits: None,
        mesh_shader_primitive_indices_clamp: true,
        emit_int_div_checks: true,
        ray_query_initialization_tracking: true,
    };
    // All entry points in one translation unit; no point-size injection and
    // no vertex pulling (both are per-pipeline decisions owned by backends).
    // No pipeline layout exists here, so binding arrays size from the shader.
    let pipeline_options = msl::PipelineOptions {
        entry_point: None,
        allow_and_force_point_size: false,
        vertex_pulling_transform: false,
        vertex_buffer_mappings: Vec::new(),
        binding_array_length_map: naga::FastHashMap::default(),
    };

    let (source, translation) = msl::write_string(module, info, &options, &pipeline_options)?;

    let mut entry_points = Vec::with_capacity(module.entry_points.len());
    for (ep, emitted) in module.entry_points.iter().zip(translation.entry_point_names) {
        let emitted_name = emitted.map_err(|source| MetalEmitError::EntryPointEmit {
            entry: ep.name.clone(),
            source: Box::new(source),
        })?;
        entry_points.push(EmittedEntryPoint {
            stage: entry_point_stage(ep.stage).map_err(|_| MetalEmitError::UnsupportedStage { stage: ep.stage })?,
            name: ep.name.clone(),
            emitted_name,
        });
    }

    Ok((source.into_bytes(), entry_points))
}

/// Deterministic Metal resource slots for every bound global: order by
/// `(group, binding)`, then assign per-class counters (buffers, textures,
/// samplers), with the runtime-array sizes buffer on the next free buffer
/// slot. This is the scheme a user Metal backend can re-derive from the
/// module alone, without a pipeline layout.
pub(crate) fn assign_msl_resource_slots(
    module: &naga::Module,
) -> Result<naga::back::msl::EntryPointResources, MetalEmitError> {
    use naga::back::msl;

    let mut bound: Vec<(naga::ResourceBinding, &naga::GlobalVariable)> = module
        .global_variables
        .iter()
        .filter_map(|(_, var)| var.binding.map(|binding| (binding, var)))
        .collect();
    bound.sort_by_key(|(binding, _)| (binding.group, binding.binding));

    let mut resources = msl::EntryPointResources::default();
    let mut buffer_slot: msl::Slot = 0;
    let mut texture_slot: msl::Slot = 0;
    let mut sampler_slot: msl::Slot = 0;

    for (binding, var) in bound {
        let target = match &module.types[var.ty].inner {
            // naga's MSL writer exposes binding arrays through an argument
            // buffer, which occupies a buffer slot regardless of element
            // type.
            naga::TypeInner::BindingArray { .. } => {
                let slot = buffer_slot;
                buffer_slot += 1;
                msl::BindTarget {
                    buffer: Some(slot),
                    ..Default::default()
                }
            }
            naga::TypeInner::Image { .. } => {
                let slot = texture_slot;
                texture_slot += 1;
                msl::BindTarget {
                    texture: Some(slot),
                    ..Default::default()
                }
            }
            naga::TypeInner::Sampler { .. } => {
                let slot = sampler_slot;
                sampler_slot += 1;
                msl::BindTarget {
                    sampler: Some(msl::BindSamplerTarget::Resource(slot)),
                    ..Default::default()
                }
            }
            _ => {
                let slot = buffer_slot;
                buffer_slot += 1;
                let mutable = match var.space {
                    naga::AddressSpace::Storage { access } => access.contains(naga::StorageAccess::STORE),
                    _ => false,
                };
                msl::BindTarget {
                    buffer: Some(slot),
                    mutable,
                    ..Default::default()
                }
            }
        };
        resources.resources.insert(binding, target);
    }

    resources.sizes_buffer = Some(buffer_slot);
    resources.immediates_buffer = buffer_slot
        .checked_add(1)
        .map(Some)
        .ok_or(MetalEmitError::BufferSlotExhausted)?;

    Ok(resources)
}

pub(crate) struct SpirvEmission {
    pub bytes: Vec<u8>,
    pub entry_points: Vec<EmittedEntryPoint>,
    pub reflection_module: naga::Module,
}

pub(crate) fn emit_spirv(module: &naga::Module, info: &naga::valid::ModuleInfo) -> Result<SpirvEmission, String> {
    use naga::back::spv;

    let has_dynamic_binding_array = module.global_variables.iter().any(|(_, variable)| {
        variable.binding.is_some()
            && matches!(
                module.types[variable.ty].inner,
                naga::TypeInner::BindingArray {
                    size: naga::ArraySize::Dynamic,
                    ..
                }
            )
    });

    // SPIR-V 1.3 (the Vulkan 1.1 baseline). Flags match wgpu's Vulkan HAL in
    // release mode: flip into Vulkan clip space, label varyings, clamp
    // fragment depth; no debug info. Workgroup zero-init uses the polyfill
    // so the modules never require VK_KHR_zero_initialize_workgroup_memory.
    // Descriptor set/binding decorations pass through from the WGSL @group/@binding pairs.
    let options = spv::Options {
        lang_version: (1, 3),
        flags: spv::WriterFlags::ADJUST_COORDINATE_SPACE
            | spv::WriterFlags::LABEL_VARYINGS
            | spv::WriterFlags::FORCE_POINT_SIZE
            | spv::WriterFlags::CLAMP_FRAG_DEPTH,
        fake_missing_bindings: true,
        binding_map: spv::BindingMap::default(),
        capabilities: None,
        bounds_check_policies: spv_bounds_checks(),
        zero_initialize_workgroup_memory: spv::ZeroInitializeWorkgroupMemoryMode::Polyfill,
        force_loop_bounding: true,
        ray_query_initialization_tracking: true,
        trace_ray_argument_validation: true,
        use_storage_input_output_16: false,
        debug_info: None,
        task_dispatch_limits: None,
        mesh_shader_primitive_indices_clamp: true,
        emit_int_div_checks: true,
    };

    // One module carrying all entry points under their WGSL names.
    let mut words = spv::write_vec(module, info, &options, None).map_err(|e| e.to_string())?;
    if has_dynamic_binding_array {
        ensure_spirv_capability(&mut words, spirv::Capability::RuntimeDescriptorArray)?;
        ensure_spirv_extension(&mut words, "SPV_EXT_descriptor_indexing")?;
    }
    if has_spirv_capability(&words, spirv::Capability::ShaderNonUniform)? {
        for capability in non_uniform_binding_capabilities(module, info)? {
            ensure_spirv_capability(&mut words, capability)?;
        }
    }

    // Retain the writer's interface changes before Vulkan type lowering.
    // Naga's reader expects scalar SampleMask I/O, while Vulkan requires arrays.
    let reflection_module = naga::front::spv::Frontend::new(
        words.iter().copied(),
        &naga::front::spv::Options {
            adjust_coordinate_space: false,
            strict_capabilities: false,
            ..Default::default()
        },
    )
    .parse()
    .map_err(|error| format!("SPIR-V reflection parsing failed: {error}"))?;
    // Storage users retain their explicit layouts; Workgroup users need
    // independent implicit layouts, and mask I/O needs one-word arrays.
    vulkan_spirv::legalize(&mut words)?;

    let mut bytes = Vec::with_capacity(words.len() * 4);
    for word in &words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }

    let mut entry_points = Vec::with_capacity(module.entry_points.len());
    for ep in &module.entry_points {
        entry_points.push(EmittedEntryPoint {
            stage: entry_point_stage(ep.stage)?,
            name: ep.name.clone(),
            emitted_name: ep.name.clone(),
        });
    }

    Ok(SpirvEmission {
        bytes,
        entry_points,
        reflection_module,
    })
}

fn non_uniform_binding_capabilities(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
) -> Result<Vec<spirv::Capability>, String> {
    let mut capabilities = Vec::new();
    let mut inspect = |function: &naga::Function, function_info: &naga::valid::FunctionInfo| -> Result<(), String> {
        for (_, expression) in function.expressions.iter() {
            let naga::Expression::Access { base, index } = *expression else {
                continue;
            };
            if function_info[index].uniformity.non_uniform_result.is_none() {
                continue;
            }
            let naga::Expression::GlobalVariable(global) = function.expressions[base] else {
                continue;
            };
            let variable = &module.global_variables[global];
            let naga::TypeInner::BindingArray { base, .. } = module.types[variable.ty].inner else {
                continue;
            };
            capabilities.push(match module.types[base].inner {
                naga::TypeInner::Sampler { .. }
                | naga::TypeInner::Image {
                    class: naga::ImageClass::Sampled { .. } | naga::ImageClass::Depth { .. },
                    ..
                } => spirv::Capability::SampledImageArrayNonUniformIndexing,
                naga::TypeInner::Image {
                    class: naga::ImageClass::Storage { .. },
                    ..
                } => spirv::Capability::StorageImageArrayNonUniformIndexing,
                _ => match variable.space {
                    naga::AddressSpace::Uniform => spirv::Capability::UniformBufferArrayNonUniformIndexing,
                    naga::AddressSpace::Storage { .. } => spirv::Capability::StorageBufferArrayNonUniformIndexing,
                    _ => {
                        return Err("SPIR-V binding array has an unsupported resource class".to_string());
                    }
                },
            });
        }
        Ok(())
    };
    for (handle, function) in module.functions.iter() {
        inspect(function, &info[handle])?;
    }
    for (index, entry_point) in module.entry_points.iter().enumerate() {
        inspect(&entry_point.function, info.get_entry_point(index))?;
    }
    capabilities.sort_unstable();
    capabilities.dedup();
    Ok(capabilities)
}

fn has_spirv_capability(words: &[u32], capability: spirv::Capability) -> Result<bool, String> {
    let mut index = SPIRV_HEADER_WORDS;
    while index < words.len() {
        let end = instruction_end(words, index)?;
        if words[index] & 0xffff != spirv::Op::Capability as u32 {
            break;
        }
        if end == index + 2 && words[index + 1] == capability as u32 {
            return Ok(true);
        }
        index = end;
    }
    Ok(false)
}

fn ensure_spirv_capability(words: &mut Vec<u32>, capability: spirv::Capability) -> Result<(), String> {
    let mut index = SPIRV_HEADER_WORDS;
    while index < words.len() {
        let end = instruction_end(words, index)?;
        if words[index] & 0xffff != spirv::Op::Capability as u32 {
            break;
        }
        if end == index + 2 && words[index + 1] == capability as u32 {
            return Ok(());
        }
        index = end;
    }
    words.splice(index..index, [0x0002_0011, capability as u32]);
    Ok(())
}

fn ensure_spirv_extension(words: &mut Vec<u32>, extension: &str) -> Result<(), String> {
    let mut index = SPIRV_HEADER_WORDS;
    while index < words.len() && words[index] & 0xffff == spirv::Op::Capability as u32 {
        index = instruction_end(words, index)?;
    }
    while index < words.len() && words[index] & 0xffff == spirv::Op::Extension as u32 {
        let end = instruction_end(words, index)?;
        if spirv_string(&words[index + 1..end])? == extension {
            return Ok(());
        }
        index = end;
    }
    let mut encoded = extension.as_bytes().to_vec();
    encoded.push(0);
    encoded.resize(encoded.len().next_multiple_of(4), 0);
    let word_count =
        u32::try_from(encoded.len() / 4 + 1).map_err(|_| "SPIR-V extension declaration exceeds u32".to_string())?;
    let mut instruction = Vec::with_capacity(word_count as usize);
    instruction.push((word_count << 16) | spirv::Op::Extension as u32);
    instruction.extend(encoded.as_chunks::<4>().0.iter().map(|&word| u32::from_le_bytes(word)));
    words.splice(index..index, instruction);
    Ok(())
}

fn instruction_end(words: &[u32], index: usize) -> Result<usize, String> {
    let count = usize::from((words[index] >> 16) as u16);
    let end = index.saturating_add(count);
    if count == 0 || end > words.len() {
        Err("SPIR-V writer produced a truncated instruction stream".to_string())
    } else {
        Ok(end)
    }
}

fn spirv_string(words: &[u32]) -> Result<String, String> {
    let bytes = words
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .take_while(|byte| *byte != 0)
        .collect::<Vec<_>>();
    String::from_utf8(bytes).map_err(|_| "SPIR-V extension name is not UTF-8".to_string())
}

pub(super) fn entry_point_stage(stage: naga::ShaderStage) -> Result<ShaderStage, String> {
    match stage {
        naga::ShaderStage::Vertex => Ok(ShaderStage::Vertex),
        naga::ShaderStage::Fragment => Ok(ShaderStage::Fragment),
        naga::ShaderStage::Compute => Ok(ShaderStage::Compute),
        naga::ShaderStage::Task
        | naga::ShaderStage::Mesh
        | naga::ShaderStage::RayGeneration
        | naga::ShaderStage::Miss
        | naga::ShaderStage::AnyHit
        | naga::ShaderStage::ClosestHit => Err(format!(
            "unsupported entry point stage {stage:?}: the engine corpus never authors this stage"
        )),
    }
}

#[cfg(test)]
#[path = "../tests/emit/backends/mod.rs"]
mod tests;
