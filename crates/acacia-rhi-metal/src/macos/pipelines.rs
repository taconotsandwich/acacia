use std::{collections::HashSet, ffi::c_void, ptr::NonNull, sync::Arc};

use acacia_rhi::{
    validation::{validate_compute_workgroup, validate_pipeline_layouts, validate_render_pipeline},
    BindingType, BufferBindingType, ComputePipelineDescriptor, ComputePipelineHandle,
    DepthStencilState, PipelineConstant, PipelineConstantValue, RenderPipelineDescriptor,
    RenderPipelineHandle, RhiError, RhiResult, ShaderAbiEntry, ShaderStage, ShaderStages,
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLCompareFunction, MTLComputePipelineState, MTLDataType, MTLDepthStencilDescriptor, MTLDevice,
    MTLFunction, MTLFunctionConstantValues, MTLLibrary, MTLRenderPipelineDescriptor,
};

use crate::MetalEntryPointExtension;

use super::{
    device::MetalDevice,
    pipeline_mapping::*,
    pipeline_validation::*,
    resolver::pipeline_binding_requirements,
    resource_validation::compare_function,
    resources::{NativeComputePipeline, NativeRenderPipeline, NativeShader},
};

impl MetalDevice {
    pub(crate) fn create_render_pipeline_impl(
        &self,
        descriptor: &RenderPipelineDescriptor,
    ) -> RhiResult<RenderPipelineHandle> {
        {
            let layouts = self.bind_group_layouts.lock();
            let layout_descriptors: RhiResult<Vec<_>> = descriptor
                .bind_group_layouts
                .iter()
                .map(|handle| {
                    layouts
                        .get(*handle)
                        .map(|layout| layout.descriptor.as_ref())
                })
                .collect();
            let layout_descriptors = layout_descriptors?;
            validate_pipeline_layouts(
                "render pipeline",
                &layout_descriptors,
                &self.info.capabilities,
            )?;
        }
        validate_render_pipeline(descriptor, &self.info.capabilities)?;
        let vertex_shader = self.shaders.lock().get(descriptor.vertex.shader)?.clone();
        let vertex_abi = find_abi(
            &vertex_shader,
            ShaderStage::Vertex,
            descriptor.vertex.entry_point,
        )?;
        let vertex_function =
            load_function(&vertex_shader, &vertex_abi, &descriptor.vertex.constants)?;
        let fragment = descriptor
            .fragment
            .as_ref()
            .map(|state| {
                let shader = self.shaders.lock().get(state.shader)?.clone();
                let abi = find_abi(&shader, ShaderStage::Fragment, state.entry_point)?;
                let function = load_function(&shader, &abi, &state.constants)?;
                Ok::<_, RhiError>((abi, function))
            })
            .transpose()?;
        self.validate_abi_layouts(
            &descriptor.bind_group_layouts,
            &vertex_abi,
            ShaderStages::VERTEX,
        )?;
        if let Some((abi, _)) = &fragment {
            self.validate_abi_layouts(&descriptor.bind_group_layouts, abi, ShaderStages::FRAGMENT)?;
        }
        let mut entry_abis = vec![&vertex_abi];
        if let Some((abi, _)) = &fragment {
            entry_abis.push(abi);
        }
        validate_immediate_size(
            descriptor.immediate_data_size,
            &self.info.capabilities,
            &entry_abis,
        )?;
        let binding_requirements = pipeline_binding_requirements(&entry_abis)?;

        let (vertex_descriptor, vertex_buffer_slots) =
            make_vertex_descriptor(&descriptor.vertex.buffers, &vertex_abi)?;
        let native = MTLRenderPipelineDescriptor::new();
        if let Some(label) = descriptor.label.as_deref() {
            native.setLabel(Some(&NSString::from_str(label)));
        }
        native.setVertexFunction(Some(&vertex_function));
        native.setVertexDescriptor(Some(&vertex_descriptor));
        native.setFragmentFunction(fragment.as_ref().map(|(_, function)| function.as_ref()));
        native.setRasterSampleCount(descriptor.multisample.count as usize);
        native.setAlphaToCoverageEnabled(descriptor.multisample.alpha_to_coverage_enabled);
        unsafe {
            native
                .setInputPrimitiveTopology(primitive_topology_class(descriptor.primitive.topology));
        }
        configure_color_targets(&native, descriptor.fragment.as_ref())?;
        if let Some(depth) = descriptor.depth_stencil {
            configure_depth_formats(&native, depth.format);
        }
        let state = self
            .native
            .newRenderPipelineStateWithDescriptor_error(&native)
            .map_err(|error| RhiError::Backend {
                backend: acacia_rhi::BackendId::METAL,
                code: "render-pipeline".to_string(),
                message: error.to_string(),
            })?;
        let depth_stencil = descriptor
            .depth_stencil
            .map(|depth| self.make_depth_stencil(depth, descriptor.label.as_deref()))
            .transpose()?;
        Ok(self.render_pipelines.lock().insert(NativeRenderPipeline {
            value: state,
            descriptor: Arc::new(descriptor.clone()),
            binding_requirements,
            depth_stencil,
            vertex_buffer_slots: Arc::from(vertex_buffer_slots),
            vertex_abi,
            fragment_abi: fragment.map(|(abi, _)| abi),
        }))
    }

    pub(crate) fn create_compute_pipeline_impl(
        &self,
        descriptor: &ComputePipelineDescriptor,
    ) -> RhiResult<ComputePipelineHandle> {
        {
            let layouts = self.bind_group_layouts.lock();
            let layout_descriptors: RhiResult<Vec<_>> = descriptor
                .bind_group_layouts
                .iter()
                .map(|handle| {
                    layouts
                        .get(*handle)
                        .map(|layout| layout.descriptor.as_ref())
                })
                .collect();
            let layout_descriptors = layout_descriptors?;
            validate_pipeline_layouts(
                "compute pipeline",
                &layout_descriptors,
                &self.info.capabilities,
            )?;
        }
        let shader = self.shaders.lock().get(descriptor.shader)?.clone();
        let abi = find_abi(&shader, ShaderStage::Compute, descriptor.entry_point)?;
        self.validate_abi_layouts(&descriptor.bind_group_layouts, &abi, ShaderStages::COMPUTE)?;
        validate_immediate_size(
            descriptor.immediate_data_size,
            &self.info.capabilities,
            &[&abi],
        )?;
        let workgroup_size = abi
            .extension
            .workgroup_size
            .expect("validated Metal compute ABI");
        validate_compute_workgroup(
            workgroup_size,
            abi.extension.workgroup_memory_size,
            &self.info.capabilities,
        )?;
        let invocations = workgroup_size
            .into_iter()
            .try_fold(1u32, u32::checked_mul)
            .expect("validated Metal workgroup invocation product");
        let function = load_function(&shader, &abi, &descriptor.constants)?;
        let state = self
            .native
            .newComputePipelineStateWithFunction_error(&function)
            .map_err(|error| RhiError::Backend {
                backend: acacia_rhi::BackendId::METAL,
                code: "compute-pipeline".to_string(),
                message: error.to_string(),
            })?;
        if invocations as usize > state.maxTotalThreadsPerThreadgroup() {
            return Err(RhiError::ShaderRejected {
                reason: format!(
                    "entry point '{}' workgroup exceeds its compiled Metal pipeline limit",
                    abi.extension.logical_entry_point
                ),
            });
        }
        let binding_requirements = pipeline_binding_requirements(&[&abi])?;
        Ok(self.compute_pipelines.lock().insert(NativeComputePipeline {
            value: state,
            descriptor: Arc::new(descriptor.clone()),
            binding_requirements,
            abi,
        }))
    }

    fn validate_abi_layouts(
        &self,
        layout_handles: &[acacia_rhi::BindGroupLayoutHandle],
        abi: &ShaderAbiEntry<MetalEntryPointExtension>,
        stage: ShaderStages,
    ) -> RhiResult<()> {
        let layouts = self.bind_group_layouts.lock();
        if abi.extension.bindings.iter().any(|mapping| {
            mapping.buffer.is_some_and(|slot| slot >= 31)
                || mapping.texture.is_some_and(|slot| slot >= 128)
                || mapping.sampler.is_some_and(|slot| slot >= 16)
        }) || abi
            .extension
            .sizes_buffer_slot
            .is_some_and(|slot| slot >= 31)
            || abi
                .extension
                .immediates_buffer_slot
                .is_some_and(|slot| slot >= 31)
        {
            return Err(RhiError::ShaderRejected {
                reason: format!(
                    "entry point '{}' uses a native Metal slot outside the backend limits",
                    abi.extension.logical_entry_point
                ),
            });
        }
        for mapping in &abi.extension.bindings {
            let layout_handle = layout_handles.get(mapping.group as usize).ok_or_else(|| {
                RhiError::InvalidDescriptor {
                    object: "pipeline",
                    reason: format!(
                        "entry point '{}' uses absent bind group {}",
                        abi.extension.logical_entry_point, mapping.group
                    ),
                }
            })?;
            let layout = layouts.get(*layout_handle)?;
            let entry = layout
                .descriptor
                .entries
                .iter()
                .find(|entry| entry.binding == mapping.binding)
                .ok_or_else(|| RhiError::InvalidDescriptor {
                    object: "pipeline",
                    reason: format!(
                        "entry point '{}' uses absent binding ({}, {})",
                        abi.extension.logical_entry_point, mapping.group, mapping.binding
                    ),
                })?;
            if !entry.visibility.contains(stage) {
                return Err(RhiError::InvalidDescriptor {
                    object: "pipeline",
                    reason: format!(
                        "binding ({}, {}) is not visible to {:?}",
                        mapping.group, mapping.binding, stage
                    ),
                });
            }
            let class_matches = match entry.ty {
                BindingType::Buffer { .. } => {
                    mapping.buffer.is_some()
                        && mapping.texture.is_none()
                        && mapping.sampler.is_none()
                }
                BindingType::Sampler(_) => {
                    mapping.buffer.is_none()
                        && mapping.texture.is_none()
                        && mapping.sampler.is_some()
                }
                BindingType::Texture { .. } | BindingType::StorageTexture { .. } => {
                    mapping.buffer.is_none()
                        && mapping.texture.is_some()
                        && mapping.sampler.is_none()
                }
            };
            if !class_matches {
                return Err(RhiError::ShaderRejected {
                    reason: format!(
                        "entry point '{}' native resource class disagrees with binding ({}, {})",
                        abi.extension.logical_entry_point, mapping.group, mapping.binding
                    ),
                });
            }
        }
        for sized in &abi.extension.sized_bindings {
            let layout = layout_handles
                .get(sized.group as usize)
                .and_then(|handle| layouts.get(*handle).ok())
                .ok_or_else(|| RhiError::ShaderRejected {
                    reason: format!(
                        "entry point '{}' sizes an absent binding",
                        abi.extension.logical_entry_point
                    ),
                })?;
            if !layout.descriptor.entries.iter().any(|entry| {
                entry.binding == sized.binding
                    && matches!(
                        entry.ty,
                        BindingType::Buffer {
                            ty: BufferBindingType::Storage { .. },
                            ..
                        }
                    )
            }) {
                return Err(RhiError::ShaderRejected {
                    reason: format!(
                        "entry point '{}' sizes a non-storage-buffer binding",
                        abi.extension.logical_entry_point
                    ),
                });
            }
        }
        Ok(())
    }

    fn make_depth_stencil(
        &self,
        state: DepthStencilState,
        label: Option<&str>,
    ) -> RhiResult<Retained<ProtocolObject<dyn objc2_metal::MTLDepthStencilState>>> {
        let descriptor = MTLDepthStencilDescriptor::new();
        descriptor.setDepthCompareFunction(
            state
                .depth_compare
                .map_or(MTLCompareFunction::Always, compare_function),
        );
        descriptor.setDepthWriteEnabled(state.depth_write_enabled.unwrap_or(false));
        if state.stencil.is_enabled() {
            descriptor.setFrontFaceStencil(Some(&stencil_descriptor(
                state.stencil.front,
                state.stencil.read_mask,
                state.stencil.write_mask,
            )));
            descriptor.setBackFaceStencil(Some(&stencil_descriptor(
                state.stencil.back,
                state.stencil.read_mask,
                state.stencil.write_mask,
            )));
        }
        if let Some(label) = label {
            descriptor.setLabel(Some(&NSString::from_str(label)));
        }
        self.native
            .newDepthStencilStateWithDescriptor(&descriptor)
            .ok_or_else(|| RhiError::ResourceExhausted {
                reason: "Metal could not allocate depth-stencil state".to_string(),
            })
    }
}

fn find_abi(
    shader: &NativeShader,
    stage: ShaderStage,
    id: acacia_rhi::ShaderEntryPointId,
) -> RhiResult<ShaderAbiEntry<MetalEntryPointExtension>> {
    shader
        .entry_points
        .iter()
        .find(|entry| entry.stage == stage && entry.id == id)
        .cloned()
        .ok_or_else(|| RhiError::ShaderRejected {
            reason: format!("Metal library has no {stage:?} entry point with ID {id:?}"),
        })
}

fn load_function(
    shader: &NativeShader,
    abi: &ShaderAbiEntry<MetalEntryPointExtension>,
    constants: &[PipelineConstant],
) -> RhiResult<Retained<ProtocolObject<dyn MTLFunction>>> {
    let name = NSString::from_str(&abi.emitted_symbol);
    let mut ids = HashSet::with_capacity(constants.len());
    if constants.iter().any(|constant| !ids.insert(constant.id)) {
        return Err(RhiError::InvalidDescriptor {
            object: "pipeline",
            reason: "specialization constant IDs must be unique".to_string(),
        });
    }
    let mut live_constants = Vec::new();
    for constant in constants {
        if let Ok(index) = abi
            .extension
            .baked_constants
            .binary_search_by_key(&constant.id, |baked| baked.id)
        {
            if !constant_values_match(constant.value, abi.extension.baked_constants[index].value) {
                return Err(RhiError::InvalidDescriptor {
                    object: "pipeline",
                    reason: format!(
                        "entry point '{}' was compiled with a different value for specialization constant {}",
                        abi.extension.logical_entry_point, constant.id
                    ),
                });
            }
        } else if abi
            .extension
            .function_constant_ids
            .binary_search(&constant.id)
            .is_ok()
        {
            live_constants.push(*constant);
        } else {
            return Err(RhiError::InvalidDescriptor {
                object: "pipeline",
                reason: format!(
                    "entry point '{}' does not declare specialization constant {}",
                    abi.extension.logical_entry_point, constant.id
                ),
            });
        }
    }
    if let Some(missing) = abi
        .extension
        .baked_constants
        .iter()
        .find(|baked| !ids.contains(&baked.id))
    {
        return Err(RhiError::InvalidDescriptor {
            object: "pipeline",
            reason: format!(
                "entry point '{}' requires baked specialization constant {}",
                abi.extension.logical_entry_point, missing.id
            ),
        });
    }
    if live_constants.is_empty() {
        return shader
            .library
            .newFunctionWithName(&name)
            .ok_or_else(|| RhiError::ShaderRejected {
                reason: format!("metallib symbol '{}' is missing", abi.emitted_symbol),
            });
    }
    let values = MTLFunctionConstantValues::new();
    for constant in live_constants {
        set_function_constant(&values, constant);
    }
    shader
        .library
        .newFunctionWithName_constantValues_error(&name, &values)
        .map_err(|error| RhiError::ShaderRejected {
            reason: error.to_string(),
        })
}

fn constant_values_match(left: PipelineConstantValue, right: PipelineConstantValue) -> bool {
    match (left, right) {
        (PipelineConstantValue::Bool(left), PipelineConstantValue::Bool(right)) => left == right,
        (PipelineConstantValue::I32(left), PipelineConstantValue::I32(right)) => left == right,
        (PipelineConstantValue::U32(left), PipelineConstantValue::U32(right)) => left == right,
        (PipelineConstantValue::F16(left), PipelineConstantValue::F16(right)) => left == right,
        (PipelineConstantValue::F32(left), PipelineConstantValue::F32(right)) => {
            left.to_bits() == right.to_bits()
        }
        _ => false,
    }
}

pub(super) fn set_function_constant(
    values: &MTLFunctionConstantValues,
    constant: PipelineConstant,
) {
    macro_rules! set {
        ($value:expr, $ty:expr) => {{
            let value = $value;
            let pointer = NonNull::from(&value).cast::<c_void>();
            unsafe {
                values.setConstantValue_type_atIndex(pointer, $ty, constant.id as usize);
            }
        }};
    }
    match constant.value {
        PipelineConstantValue::Bool(value) => set!(value, MTLDataType::Bool),
        PipelineConstantValue::I32(value) => set!(value, MTLDataType::Int),
        PipelineConstantValue::U32(value) => set!(value, MTLDataType::UInt),
        PipelineConstantValue::F16(value) => set!(value, MTLDataType::Half),
        PipelineConstantValue::F32(value) => set!(value, MTLDataType::Float),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{
        BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindGroupLayoutHandle, PipelineConstant,
        PipelineConstantValue, ShaderEntryPointId,
    };
    use objc2_metal::MTLCopyAllDevices;
    use objc2_metal::MTLFunctionConstantValues;

    use crate::{macos::capabilities::adapter_info, MetalBindingMap};

    use super::*;

    /// Groups the baseline unlit material pipeline binds: camera, empty,
    /// model, material and instance.
    const BASELINE_MATERIAL_GROUPS: u32 = 5;

    /// Group the bindless material path binds. The widest group index the
    /// material stack asks a backend to accept.
    const BINDLESS_GROUP: u32 = 6;

    fn open_device() -> MetalDevice {
        let devices = MTLCopyAllDevices();
        let native = devices
            .iter()
            .next()
            .expect("this host exposes a Metal device");
        let info = adapter_info(0, &native);
        let queue = native
            .newCommandQueue()
            .expect("Metal allocated a command queue");
        MetalDevice::new(native, queue, info)
    }

    fn uniform_layouts(device: &MetalDevice, count: u32) -> Vec<BindGroupLayoutHandle> {
        (0..count)
            .map(|index| {
                device
                    .create_bind_group_layout_impl(&BindGroupLayoutDescriptor {
                        label: Some(format!("group {index}")),
                        entries: vec![BindGroupLayoutEntry {
                            binding: 0,
                            visibility: ShaderStages::VERTEX,
                            ty: BindingType::Buffer {
                                ty: BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        }],
                    })
                    .expect("Metal accepted a single-uniform bind group layout")
            })
            .collect()
    }

    fn vertex_abi(bindings: Vec<MetalBindingMap>) -> ShaderAbiEntry<MetalEntryPointExtension> {
        let buffer_binding_requirements = bindings
            .iter()
            .filter(|mapping| mapping.buffer.is_some())
            .map(|mapping| crate::MetalBufferBindingRequirement {
                group: mapping.group,
                binding: mapping.binding,
                minimum_size: 16,
            })
            .collect();
        ShaderAbiEntry {
            id: ShaderEntryPointId::new(1, 1).expect("nonzero entry point ID"),
            stage: ShaderStage::Vertex,
            emitted_symbol: "vertex_main_0".to_string(),
            extension: MetalEntryPointExtension {
                logical_entry_point: "vertex_main".to_string(),
                workgroup_size: None,
                workgroup_memory_size: 0,
                threadgroup_memory_lengths: Vec::new(),
                immediate_data_size: None,
                sizes_buffer_slot: None,
                immediates_buffer_slot: None,
                bindings,
                sized_bindings: Vec::new(),
                buffer_binding_requirements,
                function_constant_ids: Vec::new(),
                baked_constants: Vec::new(),
            },
        }
    }

    #[test]
    fn material_group_counts_are_accepted_by_a_real_device() {
        let device = open_device();
        let limit = device.info.capabilities.limits.max_bind_groups;
        assert!(
            limit > BINDLESS_GROUP,
            "the material stack binds group {BINDLESS_GROUP}, the device advertises {limit}"
        );

        let baseline = uniform_layouts(&device, BASELINE_MATERIAL_GROUPS);
        device
            .validate_abi_layouts(&baseline, &vertex_abi(Vec::new()), ShaderStages::VERTEX)
            .expect("the baseline material pipeline layout is accepted");

        let full = uniform_layouts(&device, limit);
        device
            .validate_abi_layouts(
                &full,
                &vertex_abi(vec![MetalBindingMap {
                    group: limit - 1,
                    binding: 0,
                    buffer: Some(0),
                    texture: None,
                    sampler: None,
                }]),
                ShaderStages::VERTEX,
            )
            .expect("the widest advertised group resolves to a native slot");
    }

    #[test]
    fn typed_specialization_preserves_half_bits() {
        let values = MTLFunctionConstantValues::new();
        set_function_constant(
            &values,
            PipelineConstant {
                id: 2,
                value: PipelineConstantValue::F16(0x3c00),
            },
        );
    }
}
