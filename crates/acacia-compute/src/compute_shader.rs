use acacia_core::TextureRef;
use acacia_ecs::{Borrow, BorrowMut};
use acacia_gpu::engine::ComputeShaderRef;
use acacia_gpu::{
    ComputeBufferRegistry, ComputeDispatchQueue, ComputeDispatchSize, ComputeInput, ComputeKernel, ComputeShaderEntry,
    ComputeShaderHandle, ComputeShaderPackage, ComputeShaderRegistry, DroppedHandles, GpuDevice, PendingDispatch,
    ShaderModuleStore, check_indirect_arguments,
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
/// `ComputeShader`: it holds the inputs its kernels read and write, and queues
/// their dispatches, which run before the frame renders.
///
/// [`Self::kernel`] and [`Self::input`] look a name up once and give the handle
/// every other call takes. Handles stay good when the shader reloads, and a
/// call with one whose name the new source dropped says so.
///
/// It lives in the world's `ComputeShaderRegistry`, reached by name through
/// the script context, so it works the same from the host and from a plugin
/// image. Dropping it hands its handle to the registry's dropped list, and
/// `GpuComputePlugin` destroys the shader after the frame's dispatches, so a
/// dispatch queued just before the drop still runs.
///
/// A declared-access script declares `call_read(ComputeShader)` to ask for
/// kernels and inputs, and `call_write(ComputeShader)` to create shaders, set
/// their inputs and queue dispatches too: [`CallAccess`] says what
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
            shader.asset(|shader| shader_compute_package(shader, cache.library()))??
        };
        let compute = Self::load(ctx, package)?;
        shaders_mut(ctx)?.set_source(compute.handle, shader.asset_ref().id());
        Ok(compute)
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
        let handle = shaders.load_package(package, &gpu, &mut modules).map_err(|error| {
            ComputeShaderError::ModuleNotCreated {
                reason: error.to_string(),
            }
        })?;
        Ok(Self {
            handle,
            dropped: shaders.dropped_handles(),
        })
    }

    /// The kernel whose entry point is `name`.
    pub fn kernel(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<ComputeKernel, ComputeShaderError> {
        Ok(shaders(ctx)?.kernel(self.handle, name)?)
    }

    /// The input `name`: a member of the uniform block, a storage buffer, a
    /// sampled texture or a storage texture that a kernel uses.
    pub fn input(&self, ctx: &ScriptCtx<'_>, name: &str) -> Result<ComputeInput, ComputeShaderError> {
        Ok(shaders(ctx)?.input(self.handle, name)?)
    }

    /// Set the scalar float `input`. The value must be finite.
    pub fn set_float(
        &self,
        ctx: &mut ScriptCtx<'_>,
        input: ComputeInput,
        value: f32,
    ) -> Result<(), ComputeShaderError> {
        Ok(shaders_mut(ctx)?.set_float(self.handle, input, value)?)
    }

    /// Set the scalar int `input`.
    pub fn set_int(&self, ctx: &mut ScriptCtx<'_>, input: ComputeInput, value: i32) -> Result<(), ComputeShaderError> {
        Ok(shaders_mut(ctx)?.set_int(self.handle, input, value)?)
    }

    /// Set the vec4 `input`. The components must be finite.
    pub fn set_vector(
        &self,
        ctx: &mut ScriptCtx<'_>,
        input: ComputeInput,
        value: Vec4,
    ) -> Result<(), ComputeShaderError> {
        Ok(shaders_mut(ctx)?.set_vector(self.handle, input, value.to_array())?)
    }

    /// Bind `buffer` to the storage buffer `input`.
    pub fn set_buffer(
        &self,
        ctx: &mut ScriptCtx<'_>,
        input: ComputeInput,
        buffer: &ComputeBuffer,
    ) -> Result<(), ComputeShaderError> {
        let live = buffers(ctx)?.get(buffer.handle()).map(|_| buffer.handle());
        Ok(shaders_mut(ctx)?.set_buffer_binding(self.handle, input, live)?)
    }

    /// Bind `texture` to the sampled texture `input`.
    pub fn set_texture(
        &self,
        ctx: &mut ScriptCtx<'_>,
        input: ComputeInput,
        texture: TextureRef,
    ) -> Result<(), ComputeShaderError> {
        Ok(shaders_mut(ctx)?.set_texture_binding(self.handle, input, texture)?)
    }

    /// Bind an owned render texture `texture` to the write-only storage
    /// texture `input`.
    pub fn set_storage_texture(
        &self,
        ctx: &mut ScriptCtx<'_>,
        input: ComputeInput,
        texture: &RuntimeRenderTexture,
    ) -> Result<(), ComputeShaderError> {
        let render_texture = (
            runtime_render_texture_handle(texture),
            texture.format(),
            runtime_render_texture_sample_count(texture),
        );
        Ok(shaders_mut(ctx)?.set_storage_texture_binding(self.handle, input, Some(render_texture))?)
    }

    /// Queue `kernel`, from [`Self::kernel`], over the given positive numbers
    /// of workgroups along X, Y and Z.
    pub fn dispatch(
        &self,
        ctx: &mut ScriptCtx<'_>,
        kernel: ComputeKernel,
        groups_x: u32,
        groups_y: u32,
        groups_z: u32,
    ) -> Result<(), ComputeShaderError> {
        let size = ComputeDispatchSize::groups([groups_x, groups_y, groups_z])?;
        shaders(ctx)?.check_kernel(self.handle, kernel)?;
        self.queue(ctx, kernel, size)
    }

    /// Queue `kernel` over workgroup counts the GPU reads when the dispatch
    /// runs: three `u32`s, X, Y and Z, at `args_offset` bytes into
    /// `args_buffer`. The offset is a multiple of 4.
    pub fn dispatch_indirect(
        &self,
        ctx: &mut ScriptCtx<'_>,
        kernel: ComputeKernel,
        args_buffer: &ComputeBuffer,
        args_offset: u32,
    ) -> Result<(), ComputeShaderError> {
        shaders(ctx)?.check_kernel(self.handle, kernel)?;
        let (buffer, offset) = (args_buffer.handle(), u64::from(args_offset));
        check_indirect_arguments(&*buffers(ctx)?, buffer, offset)?;
        self.queue(ctx, kernel, ComputeDispatchSize::Indirect { buffer, offset })
    }

    /// Queue a dispatch that passed its checks.
    fn queue(
        &self,
        ctx: &mut ScriptCtx<'_>,
        kernel: ComputeKernel,
        size: ComputeDispatchSize,
    ) -> Result<(), ComputeShaderError> {
        ctx.resource_mut::<ComputeDispatchQueue>()
            .ok_or(ComputeShaderError::MissingResource("ComputeDispatchQueue"))?
            .push(PendingDispatch {
                shader_handle: self.handle,
                kernel,
                size,
            });
        Ok(())
    }
}

impl ComputeShaderRef for ComputeShader {
    fn compute_shader_bits(&self) -> u64 {
        self.handle.value()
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

fn buffers<'c>(ctx: &'c ScriptCtx<'_>) -> Result<Borrow<'c, ComputeBufferRegistry>, ComputeShaderError> {
    ctx.resource::<ComputeBufferRegistry>()
        .ok_or(ComputeShaderError::MissingResource("ComputeBufferRegistry"))
}

#[cfg(test)]
#[path = "tests/compute_shader.rs"]
mod tests;
