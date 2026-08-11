use acacia_rhi::{
    AdapterInfo, BindGroupDescriptor, BindGroupHandle, BindGroupLayoutDescriptor,
    BindGroupLayoutHandle, BufferDescriptor, BufferHandle, BufferReadback,
    ComputePipelineDescriptor, ComputePipelineHandle, ObjectHandle, OrderedSubmission, PollMode,
    QuerySetDescriptor, QuerySetHandle, RenderPipelineDescriptor, RenderPipelineHandle, RhiDevice,
    RhiError, RhiFuture, RhiResult, SamplerDescriptor, SamplerHandle, ShaderDescriptor,
    ShaderHandle, SubmissionId, SubmissionProgress, SurfaceCapabilities, SurfaceConfiguration,
    SurfaceDescriptor, SurfaceFrame, SurfaceHandle, TextureDescriptor, TextureHandle,
    TextureViewDescriptor, TextureViewHandle,
};

use super::device::VulkanDevice;

// Resource creation is implemented here; the remaining unsupported bodies are
// placeholders for the pipeline, submission, and surface commits, not permanent
// limitations of the Vulkan backend.
impl RhiDevice for VulkanDevice {
    fn adapter_info(&self) -> &AdapterInfo {
        self.adapter()
    }

    fn create_buffer(&self, descriptor: &BufferDescriptor) -> RhiResult<BufferHandle> {
        self.serialized(|| self.create_buffer_impl(descriptor))
    }

    fn create_texture(&self, descriptor: &TextureDescriptor) -> RhiResult<TextureHandle> {
        self.serialized(|| self.create_texture_impl(descriptor))
    }

    fn create_texture_view(
        &self,
        texture: TextureHandle,
        descriptor: &TextureViewDescriptor,
    ) -> RhiResult<TextureViewHandle> {
        self.serialized(|| self.create_texture_view_impl(texture, descriptor))
    }

    fn create_sampler(&self, descriptor: &SamplerDescriptor) -> RhiResult<SamplerHandle> {
        self.serialized(|| self.create_sampler_impl(descriptor))
    }

    fn create_shader(&self, _descriptor: &ShaderDescriptor) -> RhiResult<ShaderHandle> {
        Err(RhiError::Unsupported {
            operation: "Vulkan shader creation",
        })
    }

    fn create_bind_group_layout(
        &self,
        _descriptor: &BindGroupLayoutDescriptor,
    ) -> RhiResult<BindGroupLayoutHandle> {
        Err(RhiError::Unsupported {
            operation: "Vulkan bind group layout creation",
        })
    }

    fn create_bind_group(&self, _descriptor: &BindGroupDescriptor) -> RhiResult<BindGroupHandle> {
        Err(RhiError::Unsupported {
            operation: "Vulkan bind group creation",
        })
    }

    fn create_render_pipeline(
        &self,
        _descriptor: &RenderPipelineDescriptor,
    ) -> RhiResult<RenderPipelineHandle> {
        Err(RhiError::Unsupported {
            operation: "Vulkan render pipeline creation",
        })
    }

    fn create_compute_pipeline(
        &self,
        _descriptor: &ComputePipelineDescriptor,
    ) -> RhiResult<ComputePipelineHandle> {
        Err(RhiError::Unsupported {
            operation: "Vulkan compute pipeline creation",
        })
    }

    fn create_query_set(&self, _descriptor: &QuerySetDescriptor) -> RhiResult<QuerySetHandle> {
        Err(RhiError::Unsupported {
            operation: "Vulkan query set creation",
        })
    }

    fn destroy(&self, object: ObjectHandle) -> RhiResult<()> {
        self.serialized(|| self.destroy_impl(object))
    }

    fn submit(&self, _submission: OrderedSubmission) -> RhiResult<SubmissionId> {
        Err(RhiError::Unsupported {
            operation: "Vulkan submission",
        })
    }

    fn poll(&self, _mode: PollMode) -> RhiResult<SubmissionProgress> {
        Err(RhiError::Unsupported {
            operation: "Vulkan submission polling",
        })
    }

    fn read_buffer(&self, _request: BufferReadback) -> RhiFuture<'_, RhiResult<Vec<u8>>> {
        Box::pin(async move {
            Err(RhiError::Unsupported {
                operation: "Vulkan buffer readback",
            })
        })
    }

    fn create_surface(&self, _descriptor: SurfaceDescriptor) -> RhiResult<SurfaceHandle> {
        Err(RhiError::Unsupported {
            operation: "Vulkan surface creation",
        })
    }

    fn surface_capabilities(&self, _surface: SurfaceHandle) -> RhiResult<SurfaceCapabilities> {
        Err(RhiError::Unsupported {
            operation: "Vulkan surface capability queries",
        })
    }

    fn configure_surface(
        &self,
        _surface: SurfaceHandle,
        _configuration: &SurfaceConfiguration,
    ) -> RhiResult<()> {
        Err(RhiError::Unsupported {
            operation: "Vulkan surface configuration",
        })
    }

    fn acquire_surface_frame(&self, _surface: SurfaceHandle) -> RhiResult<SurfaceFrame> {
        Err(RhiError::Unsupported {
            operation: "Vulkan surface frame acquisition",
        })
    }

    fn present_surface_frame(&self, _frame: SurfaceFrame) -> RhiResult<()> {
        Err(RhiError::Unsupported {
            operation: "Vulkan surface frame presentation",
        })
    }

    fn discard_surface_frame(&self, _frame: SurfaceFrame) -> RhiResult<()> {
        Err(RhiError::Unsupported {
            operation: "Vulkan surface frame discard",
        })
    }
}
