use crate::{
    BindGroupHandle, BindGroupLayoutHandle, GraphicsCapabilities, ObjectKind, RhiError, RhiResult,
};

use super::{
    common::{invalid, require_buffer_not_mapped},
    resolver::{ResolvedBindGroup, ShaderBindingRequirement, ValidationResolver},
};

pub(super) struct PassBindings {
    groups: Vec<Option<ResolvedBindGroup>>,
}

impl PassBindings {
    pub(super) fn new(capabilities: &GraphicsCapabilities) -> Self {
        Self {
            groups: vec![None; capabilities.limits.max_bind_groups as usize],
        }
    }

    pub(super) fn set(
        &mut self,
        operation: usize,
        command: Option<usize>,
        index: u32,
        handle: BindGroupHandle,
        dynamic_offsets: &[u32],
        resolver: &dyn ValidationResolver,
    ) -> RhiResult<()> {
        let slot = self.groups.get_mut(index as usize).ok_or_else(|| {
            invalid(
                operation,
                command,
                "bind group index exceeds the device limit",
            )
        })?;
        let group = resolver.resolve_bind_group(handle)?;
        for handle in &group.buffers {
            let buffer = match resolver.resolve_buffer(*handle) {
                Ok(buffer) => buffer,
                Err(RhiError::InvalidHandle {
                    kind: ObjectKind::Buffer,
                    ..
                }) => continue,
                Err(error) => return Err(error),
            };
            require_buffer_not_mapped(operation, command, &buffer)?;
        }
        validate_dynamic_offsets(operation, command, &group, dynamic_offsets)?;
        *slot = Some(group);
        Ok(())
    }

    pub(super) fn validate(
        &self,
        operation: usize,
        command: Option<usize>,
        layouts: &[BindGroupLayoutHandle],
        requirements: &[ShaderBindingRequirement],
    ) -> RhiResult<()> {
        for (index, expected) in layouts.iter().enumerate() {
            let group = self
                .groups
                .get(index)
                .and_then(Option::as_ref)
                .ok_or_else(|| {
                    invalid(operation, command, format!("bind group {index} is not set"))
                })?;
            if group.layout != *expected {
                return Err(invalid(
                    operation,
                    command,
                    format!("bind group {index} was created from a different layout"),
                ));
            }
        }
        for requirement in requirements {
            let group = self
                .groups
                .get(requirement.group as usize)
                .and_then(Option::as_ref)
                .ok_or_else(|| {
                    invalid(operation, command, "required shader bind group is not set")
                })?;
            let Some(minimum) = requirement.minimum_buffer_size else {
                continue;
            };
            let sizes = group
                .buffer_sizes
                .iter()
                .find(|bound| bound.binding == requirement.binding)
                .ok_or_else(|| {
                    invalid(
                        operation,
                        command,
                        "required shader buffer binding is absent",
                    )
                })?;
            if sizes.sizes.iter().any(|size| *size < minimum) {
                return Err(invalid(
                    operation,
                    command,
                    format!(
                        "buffer binding {}:{} is smaller than the shader requires",
                        requirement.group, requirement.binding
                    ),
                ));
            }
        }
        Ok(())
    }
}

fn validate_dynamic_offsets(
    operation: usize,
    command: Option<usize>,
    bind_group: &ResolvedBindGroup,
    offsets: &[u32],
) -> RhiResult<()> {
    if bind_group.dynamic_bindings.len() != offsets.len() {
        return Err(invalid(
            operation,
            command,
            "bind group dynamic offset count is invalid",
        ));
    }
    for (binding, offset) in bind_group.dynamic_bindings.iter().zip(offsets) {
        let offset = u64::from(*offset);
        if binding.alignment == 0
            || !offset.is_multiple_of(binding.alignment)
            || binding
                .base_offset
                .checked_add(offset)
                .and_then(|start| start.checked_add(binding.binding_size))
                .is_none_or(|end| end > binding.buffer_size)
        {
            return Err(invalid(
                operation,
                command,
                format!(
                    "dynamic offset for binding {} is unaligned or out of bounds",
                    binding.binding
                ),
            ));
        }
    }
    Ok(())
}
