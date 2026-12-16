use std::collections::BTreeMap;

use crate::{
    BindGroupHandle, BindGroupLayoutHandle, BindingResource, BindingType, BufferBinding, BufferBindingType,
    CommandValidationError, RhiError, RhiResult, StorageTextureAccess, TextureViewHandle,
    validation::ResolvedBindGroup,
};

use super::{
    AccessPlan, BufferRange, BufferUse, CommandPosition, CommandSite, SubmissionCatalog, TextureAccess, TextureUse,
};

pub(super) struct BoundBindGroup {
    handle: BindGroupHandle,
    dynamic_offsets: Vec<u32>,
}

pub(super) type BoundBindGroups = BTreeMap<u32, BoundBindGroup>;

pub(super) fn set_bind_group(
    groups: &mut BoundBindGroups,
    index: u32,
    handle: BindGroupHandle,
    dynamic_offsets: &[u32],
) {
    groups.insert(
        index,
        BoundBindGroup {
            handle,
            dynamic_offsets: dynamic_offsets.to_vec(),
        },
    );
}

pub(super) fn collect_bind_group_accesses(
    position: CommandPosition,
    layouts: &[BindGroupLayoutHandle],
    groups: &BoundBindGroups,
    catalog: &dyn SubmissionCatalog,
    plan: &mut AccessPlan,
) -> RhiResult<()> {
    for (group_index, layout_handle) in layouts.iter().enumerate() {
        let Some(bound) = groups.get(&(group_index as u32)) else {
            continue;
        };
        let group = catalog.resolve_bind_group(bound.handle)?;
        let entries = catalog.bind_group_entries(bound.handle)?;
        let layout = catalog.resolve_bind_group_layout(*layout_handle)?;
        let dynamic_offsets = dynamic_offsets_by_binding(&group, &bound.dynamic_offsets);
        for declaration in &layout.descriptor.entries {
            let Some(entry) = entries.iter().find(|entry| entry.binding == declaration.binding) else {
                continue;
            };
            match &entry.resource {
                BindingResource::Buffer(binding) => collect_buffer_binding(
                    position,
                    declaration.binding,
                    *binding,
                    declaration.ty,
                    &dynamic_offsets,
                    catalog,
                    plan,
                )?,
                BindingResource::BufferArray(bindings) => {
                    for binding in bindings {
                        collect_buffer_binding(
                            position,
                            declaration.binding,
                            *binding,
                            declaration.ty,
                            &dynamic_offsets,
                            catalog,
                            plan,
                        )?;
                    }
                }
                BindingResource::Sampler(_) | BindingResource::SamplerArray(_) => {}
                BindingResource::TextureView(view) => {
                    collect_texture_binding(position, *view, declaration.ty, catalog, plan)?;
                }
                BindingResource::TextureViewArray(views) => {
                    for view in views {
                        collect_texture_binding(position, *view, declaration.ty, catalog, plan)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn collect_buffer_binding(
    position: CommandPosition,
    binding_number: u32,
    binding: BufferBinding,
    declaration: BindingType,
    dynamic_offsets: &BTreeMap<u32, u64>,
    catalog: &dyn SubmissionCatalog,
    plan: &mut AccessPlan,
) -> RhiResult<()> {
    let (ty, has_dynamic_offset) = match declaration {
        BindingType::Buffer {
            ty,
            has_dynamic_offset,
            min_binding_size: _,
        } => (ty, has_dynamic_offset),
        BindingType::Sampler(_)
        | BindingType::Texture {
            sample_type: _,
            view_dimension: _,
            multisampled: _,
        }
        | BindingType::StorageTexture {
            access: _,
            format: _,
            view_dimension: _,
        } => return Ok(()),
    };
    let dynamic_offset = if has_dynamic_offset {
        dynamic_offsets.get(&binding_number).copied().unwrap_or(0)
    } else {
        0
    };
    let offset = binding
        .offset
        .checked_add(dynamic_offset)
        .ok_or(RhiError::InvalidCommand {
            operation: position.operation,
            command: match position.site {
                CommandSite::PassBegin | CommandSite::PassEnd => None,
                CommandSite::Command(command) => Some(command),
            },
            pass: None,
            reason: CommandValidationError::DynamicBufferOffsetOverflow {
                binding: binding_number,
                base_offset: binding.offset,
                dynamic_offset,
            },
        })?;
    let usage = match ty {
        BufferBindingType::Uniform => BufferUse::UniformRead,
        BufferBindingType::Storage { read_only: true } => BufferUse::StorageRead,
        BufferBindingType::Storage { read_only: false } => BufferUse::StorageReadWrite,
    };
    plan.push_buffer(
        position,
        binding.buffer,
        BufferRange {
            offset,
            size: binding.size,
        },
        usage,
        catalog,
    )
}

fn collect_texture_binding(
    position: CommandPosition,
    handle: TextureViewHandle,
    declaration: BindingType,
    catalog: &dyn SubmissionCatalog,
    plan: &mut AccessPlan,
) -> RhiResult<()> {
    let usage = match declaration {
        BindingType::Buffer {
            ty: _,
            has_dynamic_offset: _,
            min_binding_size: _,
        }
        | BindingType::Sampler(_) => return Ok(()),
        BindingType::Texture {
            sample_type: _,
            view_dimension: _,
            multisampled: _,
        } => TextureUse::SampledRead,
        BindingType::StorageTexture {
            access,
            format: _,
            view_dimension: _,
        } => match access {
            StorageTextureAccess::ReadOnly => TextureUse::StorageRead,
            StorageTextureAccess::WriteOnly | StorageTextureAccess::ReadWrite | StorageTextureAccess::Atomic => {
                TextureUse::StorageReadWrite
            }
        },
    };
    let view = catalog.resolve_texture_view(handle)?;
    plan.textures.push(TextureAccess {
        position,
        texture: view.texture,
        range: view.range,
        aspect: view.aspect,
        usage,
    });
    Ok(())
}

/// A submission's dynamic offsets are positional: the nth offset belongs to the nth dynamic
/// binding of the group, which is the same pairing the submission validator uses.
fn dynamic_offsets_by_binding(group: &ResolvedBindGroup, offsets: &[u32]) -> BTreeMap<u32, u64> {
    group
        .dynamic_bindings
        .iter()
        .zip(offsets)
        .map(|(dynamic, offset)| (dynamic.binding, u64::from(*offset)))
        .collect()
}
