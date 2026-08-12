//! Backend codegen for corpus emission: fixed naga options and the per-target
//! writers. The option choices mirror what wgpu's Metal and Vulkan HALs use
//! at their defaults; exact parity with wgpu internals is not a goal.

use super::{EmittedEntryPoint, EntryPointStage};

const SPIRV_HEADER_WORDS: usize = 5;

pub(crate) fn parse_and_validate(
    wgsl: &str,
) -> Result<(naga::Module, naga::valid::ModuleInfo), String> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| e.emit_to_string(wgsl))?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|e| e.emit_to_string(wgsl))?;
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
    naga::back::pipeline_constants::process_overrides(
        module,
        info,
        None,
        &naga::back::PipelineConstants::default(),
    )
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
) -> Result<(Vec<u8>, Vec<EmittedEntryPoint>), String> {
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
    };
    // All entry points in one translation unit; no point-size injection and
    // no vertex pulling (both are per-pipeline decisions owned by backends).
    let pipeline_options = msl::PipelineOptions {
        entry_point: None,
        allow_and_force_point_size: false,
        vertex_pulling_transform: false,
        vertex_buffer_mappings: Vec::new(),
    };

    let (source, translation) =
        msl::write_string(module, info, &options, &pipeline_options).map_err(|e| e.to_string())?;

    let mut entry_points = Vec::with_capacity(module.entry_points.len());
    for (index, ep) in module.entry_points.iter().enumerate() {
        let emitted_name = translation.entry_point_names[index]
            .as_ref()
            .map_err(|e| format!("entry point '{}': {e}", ep.name))?
            .clone();
        entry_points.push(EmittedEntryPoint {
            stage: entry_point_stage(ep.stage)?,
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
) -> Result<naga::back::msl::EntryPointResources, String> {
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
                    naga::AddressSpace::Storage { access } => {
                        access.contains(naga::StorageAccess::STORE)
                    }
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
        .ok_or_else(|| "buffer slot space exhausted".to_string())?;

    Ok(resources)
}

pub(crate) fn emit_spirv(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
) -> Result<(Vec<u8>, Vec<EmittedEntryPoint>), String> {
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
        use_storage_input_output_16: false,
        debug_info: None,
        task_dispatch_limits: None,
        mesh_shader_primitive_indices_clamp: true,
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

    Ok((bytes, entry_points))
}

fn non_uniform_binding_capabilities(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
) -> Result<Vec<spirv::Capability>, String> {
    let mut capabilities = Vec::new();
    let mut inspect = |function: &naga::Function,
                       function_info: &naga::valid::FunctionInfo|
     -> Result<(), String> {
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
                    naga::AddressSpace::Uniform => {
                        spirv::Capability::UniformBufferArrayNonUniformIndexing
                    }
                    naga::AddressSpace::Storage { .. } => {
                        spirv::Capability::StorageBufferArrayNonUniformIndexing
                    }
                    _ => {
                        return Err(
                            "SPIR-V binding array has an unsupported resource class".to_string()
                        );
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

fn ensure_spirv_capability(
    words: &mut Vec<u32>,
    capability: spirv::Capability,
) -> Result<(), String> {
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
    let word_count = u32::try_from(encoded.len() / 4 + 1)
        .map_err(|_| "SPIR-V extension declaration exceeds u32".to_string())?;
    let mut instruction = Vec::with_capacity(word_count as usize);
    instruction.push((word_count << 16) | spirv::Op::Extension as u32);
    instruction.extend(
        encoded
            .chunks_exact(4)
            .map(|word| u32::from_le_bytes(word.try_into().unwrap())),
    );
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

pub(super) fn entry_point_stage(stage: naga::ShaderStage) -> Result<EntryPointStage, String> {
    match stage {
        naga::ShaderStage::Vertex => Ok(EntryPointStage::Vertex),
        naga::ShaderStage::Fragment => Ok(EntryPointStage::Fragment),
        naga::ShaderStage::Compute => Ok(EntryPointStage::Compute),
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
mod tests {
    use super::*;

    fn words(bytes: &[u8]) -> Vec<u32> {
        bytes
            .chunks_exact(4)
            .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
            .collect()
    }

    fn declarations(words: &[u32]) -> Vec<spirv::Capability> {
        let mut declarations = Vec::new();
        let mut index = 5;
        while index < words.len() {
            let instruction = words[index];
            let word_count = usize::from((instruction >> 16) as u16);
            if instruction & 0xffff == spirv::Op::Capability as u32 {
                declarations.push(spirv::Capability::from_u32(words[index + 1]).unwrap());
            }
            index += word_count;
        }
        declarations
    }

    fn opcodes(words: &[u32]) -> Vec<u32> {
        let mut opcodes = Vec::new();
        let mut index = 5;
        while index < words.len() {
            let instruction = words[index];
            opcodes.push(instruction & 0xffff);
            index += usize::from((instruction >> 16) as u16);
        }
        opcodes
    }

    #[test]
    fn spirv_declares_runtime_arrays_and_polyfills_f16_io() {
        let source = r#"enable f16;

@group(0) @binding(0)
var textures: binding_array<texture_2d<f32>>;
@group(0) @binding(1)
var texture_sampler: sampler;

@fragment
fn main(
    @builtin(position) position: vec4<f32>,
    @location(0) value: f16,
) -> @location(0) vec4<f32> {
    return textureSample(
        textures[u32(position.x)],
        texture_sampler,
        vec2<f32>(f32(value)),
    );
}
"#;
        let (module, info) = parse_and_validate(source).unwrap();
        let (bytes, _) = emit_spirv(&module, &info).unwrap();
        let words = words(&bytes);
        let declarations = declarations(&words);
        let opcodes = opcodes(&words);

        assert!(!declarations.contains(&spirv::Capability::StorageInputOutput16));
        assert!(declarations.contains(&spirv::Capability::RuntimeDescriptorArray));
        assert!(declarations.contains(&spirv::Capability::SampledImageArrayNonUniformIndexing));
        assert!(opcodes.contains(&(spirv::Op::TypeRuntimeArray as u32)));
        assert!(spirv_extensions(&words).contains(&"SPV_EXT_descriptor_indexing".to_string()));

        let options = naga::front::spv::Options {
            adjust_coordinate_space: false,
            strict_capabilities: false,
            ..Default::default()
        };
        let parsed = naga::front::spv::parse_u8_slice(&bytes, &options).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&parsed)
        .unwrap();
    }

    #[test]
    fn spirv_emits_point_size_for_vertex_entry_points() {
        let source = r#"struct VertexOutput {
    @builtin(position) position: vec4<f32>,
}

@vertex
fn main() -> VertexOutput {
    var output: VertexOutput;
    output.position = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    return output;
}
"#;
        let (module, info) = parse_and_validate(source).unwrap();
        let (bytes, _) = emit_spirv(&module, &info).unwrap();
        let options = naga::front::spv::Options {
            adjust_coordinate_space: false,
            strict_capabilities: false,
            ..Default::default()
        };
        let parsed = naga::front::spv::parse_u8_slice(&bytes, &options).unwrap();
        let result = parsed.entry_points[0].function.result.as_ref().unwrap();
        let has_point_size = match &parsed.types[result.ty].inner {
            naga::TypeInner::Struct { members, .. } => members.iter().any(|member| {
                member.binding == Some(naga::Binding::BuiltIn(naga::BuiltIn::PointSize))
            }),
            _ => result.binding == Some(naga::Binding::BuiltIn(naga::BuiltIn::PointSize)),
        };
        assert!(has_point_size);
    }

    #[test]
    fn spirv_only_declares_used_non_uniform_capabilities() {
        let source = r#"struct Params {
    value: vec4<f32>,
}

@group(0) @binding(0)
var textures: binding_array<texture_2d<f32>>;
@group(0) @binding(1)
var texture_sampler: sampler;
@group(0) @binding(2)
var<uniform> params: binding_array<Params, 4>;

@fragment
fn main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return textureSample(
        textures[u32(position.x)],
        texture_sampler,
        vec2<f32>(0.5),
    ) + params[0].value;
}
"#;
        let (module, info) = parse_and_validate(source).unwrap();
        let (bytes, _) = emit_spirv(&module, &info).unwrap();
        let declarations = declarations(&words(&bytes));

        assert!(declarations.contains(&spirv::Capability::SampledImageArrayNonUniformIndexing));
        assert!(!declarations.contains(&spirv::Capability::UniformBufferArrayNonUniformIndexing));
    }

    #[test]
    fn spirv_restricts_buffer_accesses() {
        assert_eq!(
            spv_bounds_checks().buffer,
            naga::proc::BoundsCheckPolicy::Restrict
        );
    }

    fn spirv_extensions(words: &[u32]) -> Vec<String> {
        let mut extensions = Vec::new();
        let mut index = SPIRV_HEADER_WORDS;
        while index < words.len() {
            let end = instruction_end(words, index).unwrap();
            if words[index] & 0xffff == spirv::Op::Extension as u32 {
                extensions.push(spirv_string(&words[index + 1..end]).unwrap());
            }
            index = end;
        }
        extensions
    }
}
