use acacia_core::TextureRef;
use acacia_ecs::{Borrow, BorrowMut};
use acacia_gpu::{
    ComputeBufferRegistry, ComputeDispatchQueue, ComputeDispatchSize, ComputeShaderEntry, ComputeShaderHandle,
    ComputeShaderPackage, ComputeShaderRegistry, DroppedHandles, GpuDevice, PendingDispatch, ShaderModuleStore,
    check_indirect_arguments,
};
use acacia_rendering_script::RuntimeRenderTexture;
use acacia_rendering_script::engine::{runtime_render_texture_handle, runtime_render_texture_sample_count};
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::{AssetHandle, ScriptCtx};
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};
use acacia_shader::engine::shader_compute_package;
use acacia_shader::{Shader, ShaderVariantCache};
use glam::Vec4;

use crate::{ComputeBuffer, ComputeShaderError};

/// A compute shader created from a baked [`Shader`] asset, the twin of C#
/// `ComputeShader`: it holds the parameters and buffers its kernels read, and
/// queues their dispatches, which run before the frame renders.
///
/// It lives in the world's `ComputeShaderRegistry`, reached by name through
/// the script context, so it works the same from the host and from a plugin
/// image. Dropping it hands its handle to the registry's dropped list, and
/// `GpuComputePlugin` destroys the shader after the frame's dispatches, so a
/// dispatch queued just before the drop still runs.
///
/// A declared-access script declares `call_read(ComputeShader)` to find
/// kernels, and `call_write(ComputeShader)` to create shaders, set their
/// parameters and buffers and queue dispatches too: [`CallAccess`] says what
/// those calls reach.
pub struct ComputeShader {
    handle: ComputeShaderHandle,
    dropped: DroppedHandles<ComputeShaderEntry>,
}

impl CallAccess for ComputeShader {
    const READ: &'static [LayoutClaim] = &[layout_claim::<ComputeShaderRegistry>(
        "ComputeShaderRegistry",
        CLAIM_AXIS_RESOURCE_READ,
    )];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<ComputeShaderRegistry>("ComputeShaderRegistry", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<ShaderModuleStore>("ShaderModuleStore", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<ComputeDispatchQueue>("ComputeDispatchQueue", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<GpuDevice>("GpuDevice", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<ShaderVariantCache>("ShaderVariantCache", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<ComputeBufferRegistry>("ComputeBufferRegistry", CLAIM_AXIS_RESOURCE_READ),
    ];
}

impl ComputeShader {
    /// Create a compute shader from the loaded baked shader asset `shader`.
    pub fn new(ctx: &mut ScriptCtx<'_>, shader: &AssetHandle<Shader>) -> Result<Self, ComputeShaderError> {
        let package = {
            let cache = ctx
                .resource::<ShaderVariantCache>()
                .ok_or(ComputeShaderError::MissingResource("ShaderVariantCache"))?;
            shader
                .asset(|shader| shader_compute_package(shader, cache.library()))?
                .map_err(|error| ComputeShaderError::ComputePackage(error.to_string()))?
        };
        Self::load(ctx, package)
    }

    /// Register `package` with a new shader module, through
    /// `ComputeShaderRegistry::load_package` with the registry and the module
    /// store lent together.
    fn load(ctx: &mut ScriptCtx<'_>, package: ComputeShaderPackage) -> Result<Self, ComputeShaderError> {
        let gpu = ctx
            .resource::<GpuDevice>()
            .ok_or(ComputeShaderError::MissingResource("GpuDevice"))?
            .clone();
        let (shaders, modules) = ctx.resources_mut::<(ComputeShaderRegistry, ShaderModuleStore)>();
        let mut shaders = shaders.ok_or(ComputeShaderError::MissingResource("ComputeShaderRegistry"))?;
        let mut modules = modules.ok_or(ComputeShaderError::MissingResource("ShaderModuleStore"))?;
        let handle = shaders
            .load_package(package, &gpu, &mut modules)
            .map_err(|error| ComputeShaderError::ShaderModule(error.to_string()))?;
        Ok(Self {
            handle,
            dropped: shaders.dropped_handles(),
        })
    }

    /// The index of the kernel whose entry point is `name`, or `None` when
    /// the shader has no such kernel or the world no compute shaders.
    pub fn find_kernel(&self, ctx: &ScriptCtx<'_>, name: &str) -> Option<usize> {
        shaders(ctx).ok()?.find_kernel(self.handle, name)
    }

    /// Set the scalar float uniform `name`, which must be finite.
    pub fn set_float(&self, ctx: &mut ScriptCtx<'_>, name: &str, value: f32) -> Result<(), ComputeShaderError> {
        Ok(shaders_mut(ctx)?.set_float(self.handle, name, value)?)
    }

    /// Set the scalar int uniform `name`.
    pub fn set_int(&self, ctx: &mut ScriptCtx<'_>, name: &str, value: i32) -> Result<(), ComputeShaderError> {
        Ok(shaders_mut(ctx)?.set_int(self.handle, name, value)?)
    }

    /// Set the vec4 uniform `name`, whose components must be finite.
    pub fn set_vector(&self, ctx: &mut ScriptCtx<'_>, name: &str, value: Vec4) -> Result<(), ComputeShaderError> {
        Ok(shaders_mut(ctx)?.set_vector(self.handle, name, value.to_array())?)
    }

    /// Bind `buffer` to the storage binding `name`.
    pub fn set_buffer(
        &self,
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        buffer: &ComputeBuffer,
    ) -> Result<(), ComputeShaderError> {
        if shaders_mut(ctx)?.set_buffer_binding(self.handle, name, buffer.handle().value()) {
            Ok(())
        } else {
            Err(ComputeShaderError::InvalidShaderHandle)
        }
    }

    /// Bind `texture` to the sampled texture binding `name`.
    pub fn set_texture(
        &self,
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        texture: TextureRef,
    ) -> Result<(), ComputeShaderError> {
        Ok(shaders_mut(ctx)?.set_texture_binding(self.handle, name, texture)?)
    }

    /// Bind an owned render texture `texture` to the write-only storage
    /// texture binding `name`.
    pub fn set_storage_texture(
        &self,
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        texture: &RuntimeRenderTexture,
    ) -> Result<(), ComputeShaderError> {
        Ok(shaders_mut(ctx)?.set_storage_texture_binding(
            self.handle,
            name,
            runtime_render_texture_handle(texture),
            texture.format(),
            runtime_render_texture_sample_count(texture),
        )?)
    }

    /// Queue kernel `kernel_index`, from [`Self::find_kernel`], over the given
    /// positive numbers of workgroups along X, Y and Z.
    pub fn dispatch(
        &self,
        ctx: &mut ScriptCtx<'_>,
        kernel_index: usize,
        thread_groups_x: u32,
        thread_groups_y: u32,
        thread_groups_z: u32,
    ) -> Result<(), ComputeShaderError> {
        let size = ComputeDispatchSize::groups([thread_groups_x, thread_groups_y, thread_groups_z])?;
        shaders(ctx)?.check_kernel(self.handle, kernel_index)?;
        self.queue(ctx, kernel_index, size)
    }

    /// Queue kernel `kernel_index` over workgroup counts the GPU reads when the
    /// dispatch runs: three `u32`s, X, Y and Z, at `args_offset` bytes into
    /// `args_buffer`, an `IndirectArguments` buffer. The offset is a multiple
    /// of 4.
    pub fn dispatch_indirect(
        &self,
        ctx: &mut ScriptCtx<'_>,
        kernel_index: usize,
        args_buffer: &ComputeBuffer,
        args_offset: u32,
    ) -> Result<(), ComputeShaderError> {
        shaders(ctx)?.check_kernel(self.handle, kernel_index)?;
        let size = ComputeDispatchSize::Indirect {
            buffer: args_buffer.handle(),
            offset: u64::from(args_offset),
        };
        {
            let buffers = ctx
                .resource::<ComputeBufferRegistry>()
                .ok_or(ComputeShaderError::MissingResource("ComputeBufferRegistry"))?;
            check_indirect_arguments(&buffers, args_buffer.handle(), u64::from(args_offset))?;
        }
        self.queue(ctx, kernel_index, size)
    }

    /// Queue a dispatch that passed its checks.
    fn queue(
        &self,
        ctx: &mut ScriptCtx<'_>,
        kernel_index: usize,
        size: ComputeDispatchSize,
    ) -> Result<(), ComputeShaderError> {
        ctx.resource_mut::<ComputeDispatchQueue>()
            .ok_or(ComputeShaderError::MissingResource("ComputeDispatchQueue"))?
            .push(PendingDispatch {
                shader_handle: self.handle,
                kernel_index,
                size,
            });
        Ok(())
    }
}

impl Drop for ComputeShader {
    fn drop(&mut self) {
        self.dropped.push(self.handle);
    }
}

fn shaders<'c>(ctx: &'c ScriptCtx<'_>) -> Result<Borrow<'c, ComputeShaderRegistry>, ComputeShaderError> {
    ctx.resource::<ComputeShaderRegistry>()
        .ok_or(ComputeShaderError::MissingResource("ComputeShaderRegistry"))
}

fn shaders_mut<'c>(ctx: &'c mut ScriptCtx<'_>) -> Result<BorrowMut<'c, ComputeShaderRegistry>, ComputeShaderError> {
    ctx.resource_mut::<ComputeShaderRegistry>()
        .ok_or(ComputeShaderError::MissingResource("ComputeShaderRegistry"))
}

#[cfg(test)]
#[path = "tests/compute_shader.rs"]
mod tests;
