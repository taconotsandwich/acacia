use std::{any::Any, cell::RefCell, future::Future, ops::Range, pin::Pin, rc::Rc, sync::Arc};

use crate::{
    AdapterInfo, BackendId, BindGroupDescriptor, BindGroupHandle, BindGroupLayoutDescriptor, BindGroupLayoutHandle,
    BufferDescriptor, BufferHandle, ComputePipelineDescriptor, ComputePipelineHandle, Fact, GraphicsRequirements,
    ObjectHandle, OrderedSubmission, QuerySetDescriptor, QuerySetHandle, RenderPipelineDescriptor,
    RenderPipelineHandle, RhiResult, SamplerDescriptor, SamplerHandle, ShaderDescriptor, ShaderHandle,
    SharedSurfaceTarget, SurfaceCapabilities, SurfaceConfiguration, SurfaceDescriptor, SurfaceFrame, SurfaceHandle,
    TextureDescriptor, TextureHandle, TextureViewDescriptor, TextureViewHandle, VideoDecodeProfile,
};

/// The only permitted operations on a decoder-owned IOSurface are sampling and readback.
#[cfg(target_os = "macos")]
pub const NV12_PLANE_USAGE: crate::TextureUsages =
    crate::TextureUsages::TEXTURE_BINDING.union(crate::TextureUsages::COPY_SRC);

pub type RhiFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

/// Called once with the bytes of a mapped buffer range.
pub type BufferVisit<'a> = Box<dyn FnMut(&[u8]) + 'a>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceDescriptor {
    pub label: Option<String>,
    pub requirements: GraphicsRequirements,
    pub optional_features: crate::GraphicsFeatures,
}

#[derive(Debug, Clone)]
pub struct AdapterRequest {
    pub adapter_index: u32,
    pub compatible_surface: Option<SharedSurfaceTarget>,
    pub device: DeviceDescriptor,
}

pub struct OpenedDevice {
    pub adapter: AdapterInfo,
    pub device: Arc<dyn RhiDevice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct SubmissionId(u64);

impl SubmissionId {
    #[must_use]
    pub const fn new(value: u64) -> Option<Self> {
        if value == 0 { None } else { Some(Self(value)) }
    }

    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollMode {
    Poll,
    WaitFor(SubmissionId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubmissionProgress {
    pub latest_submitted: Option<SubmissionId>,
    pub latest_completed: Option<SubmissionId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BufferReadback {
    pub buffer: BufferHandle,
    pub range: Range<u64>,
    pub after: SubmissionId,
}

pub trait RhiBackendFactory: Send + Sync {
    fn backend_id(&self) -> BackendId;

    fn enumerate_adapters(
        &self,
        compatible_surface: Option<SharedSurfaceTarget>,
    ) -> RhiFuture<'_, RhiResult<Vec<AdapterInfo>>>;

    fn open_device(&self, request: AdapterRequest) -> RhiFuture<'_, RhiResult<OpenedDevice>>;
}

pub trait RhiDevice: Send + Sync {
    /// Returns this backend device for narrowly scoped native interop.
    ///
    /// Native integrations downcast only to the backend they explicitly
    /// support. Keeping the hook here avoids publishing backend-owned handles
    /// through the renderer-independent RHI contract.
    fn as_any(&self) -> &(dyn Any + Send + Sync);

    fn adapter_info(&self) -> &AdapterInfo;

    fn video_decode_profile_support(&self, profile: VideoDecodeProfile) -> RhiResult<Fact<bool>>;

    fn create_buffer(&self, descriptor: &BufferDescriptor) -> RhiResult<BufferHandle>;
    fn create_texture(&self, descriptor: &TextureDescriptor) -> RhiResult<TextureHandle>;
    fn create_texture_view(
        &self,
        texture: TextureHandle,
        descriptor: &TextureViewDescriptor,
    ) -> RhiResult<TextureViewHandle>;
    fn create_sampler(&self, descriptor: &SamplerDescriptor) -> RhiResult<SamplerHandle>;
    fn create_shader(&self, descriptor: &ShaderDescriptor) -> RhiResult<ShaderHandle>;
    fn create_bind_group_layout(&self, descriptor: &BindGroupLayoutDescriptor) -> RhiResult<BindGroupLayoutHandle>;
    fn create_bind_group(&self, descriptor: &BindGroupDescriptor) -> RhiResult<BindGroupHandle>;
    fn create_render_pipeline(&self, descriptor: &RenderPipelineDescriptor) -> RhiResult<RenderPipelineHandle>;
    fn create_compute_pipeline(&self, descriptor: &ComputePipelineDescriptor) -> RhiResult<ComputePipelineHandle>;
    fn create_query_set(&self, descriptor: &QuerySetDescriptor) -> RhiResult<QuerySetHandle>;

    /// Invalidates the handle immediately. The backend retains native storage
    /// until every earlier submission that used it has completed.
    fn destroy(&self, object: ObjectHandle) -> RhiResult<()>;

    fn submit(&self, submission: OrderedSubmission<'_>) -> RhiResult<SubmissionId>;
    /// Submit commands and, when supported by the backend, schedule acquired
    /// surface frames on the same native queue submission.
    fn submit_with_present(
        &self,
        submission: OrderedSubmission<'_>,
        surface_frames: &[crate::SurfaceFrameHandle],
    ) -> RhiResult<SubmissionId> {
        let _ = surface_frames;
        self.submit(submission)
    }
    fn poll(&self, mode: PollMode) -> RhiResult<SubmissionProgress>;

    /// Maps `request.range` once its submission has completed and calls `visit` once with the
    /// mapped bytes. `visit` may run while the backend holds its own locks, so it must not call
    /// back into this device.
    fn map_buffer<'a>(&'a self, request: BufferReadback, visit: BufferVisit<'a>) -> RhiFuture<'a, RhiResult<()>>;

    /// Copies `request.range` out once its submission has completed. The mapping starts before
    /// this returns, as a backend may look the buffer up when `map_buffer` is called.
    fn read_buffer(&self, request: BufferReadback) -> RhiFuture<'_, RhiResult<Vec<u8>>> {
        let bytes = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&bytes);
        let mapped = self.map_buffer(
            request,
            Box::new(move |mapped: &[u8]| sink.borrow_mut().extend_from_slice(mapped)),
        );
        Box::pin(async move {
            mapped.await?;
            Ok(bytes.take())
        })
    }

    /// How the CPU writes submitted so far reached their destinations.
    fn transfer_statistics(&self) -> crate::TransferStatistics;

    /// Whether every submission that used `buffer` has completed. Never waits, but retires
    /// submissions that have completed since the last poll. A backend that does not track
    /// buffer use answers `false`.
    fn buffer_idle(&self, buffer: BufferHandle) -> RhiResult<bool>;

    /// Polls timestamp results without waiting for the GPU. `None` means not ready.
    /// Retain the query set and do not reuse its slots until the result is consumed.
    fn read_timestamps(&self, _request: &crate::TimestampReadback) -> RhiResult<Option<crate::TimestampResults>> {
        Err(crate::RhiError::Unsupported {
            operation: "timestamp readback",
        })
    }

    /// Creates a texture whose memory another process can import, and exports that memory.
    ///
    /// The descriptor must pass [`crate::validate_shared_texture_descriptor`]. Between
    /// submissions the texture rests in a state every device sharing it expects, so each process
    /// orders only its own use of it. A backend that cannot share textures answers
    /// [`crate::RhiError::Unsupported`].
    fn create_shared_texture(
        &self,
        _descriptor: &TextureDescriptor,
    ) -> RhiResult<(TextureHandle, crate::SharedTextureMemory)> {
        Err(crate::RhiError::Unsupported {
            operation: "shared textures",
        })
    }

    /// Imports memory another device exported with [`RhiDevice::create_shared_texture`] for the
    /// same descriptor. Fails when the memory came from another adapter or driver.
    fn import_shared_texture(
        &self,
        _descriptor: &TextureDescriptor,
        _memory: crate::SharedTextureMemory,
    ) -> RhiResult<TextureHandle> {
        Err(crate::RhiError::Unsupported {
            operation: "shared textures",
        })
    }

    /// Import one read-only plane of a decoder-owned NV12 IOSurface. The
    /// backend holds the pixel buffer until the last sampling submission retires.
    #[cfg(target_os = "macos")]
    fn import_nv12_plane(
        &self,
        _descriptor: &TextureDescriptor,
        _port: &crate::MachSendRight,
        _pixel_buffer: std::sync::Arc<dyn Send + Sync>,
    ) -> RhiResult<TextureHandle> {
        Err(crate::RhiError::Unsupported {
            operation: "NV12 IOSurface import",
        })
    }

    fn create_surface(&self, descriptor: SurfaceDescriptor) -> RhiResult<SurfaceHandle>;
    fn surface_capabilities(&self, surface: SurfaceHandle) -> RhiResult<SurfaceCapabilities>;
    fn configure_surface(&self, surface: SurfaceHandle, configuration: &SurfaceConfiguration) -> RhiResult<()>;
    /// Acquire the next frame. Deferred backends return Pending and wake the
    /// latest supplied waker when polling can produce a frame or an error.
    /// Repeated polls must not enqueue additional acquisitions. Reconfiguration
    /// cancels the pending generation; callers must poll again after configuring.
    /// Backends with synchronous native acquisition may return Ready directly.
    fn acquire_surface_frame(
        &self,
        surface: SurfaceHandle,
        waker: &std::task::Waker,
    ) -> RhiResult<std::task::Poll<SurfaceFrame>>;
    /// Consumes the frame and invalidates its transient texture handle.
    fn present_surface_frame(&self, frame: SurfaceFrame) -> RhiResult<()>;
    /// Consumes the frame without presentation and invalidates its texture.
    fn discard_surface_frame(&self, frame: SurfaceFrame) -> RhiResult<()>;
}

#[cfg(test)]
#[path = "tests/backend/mod.rs"]
mod tests;
