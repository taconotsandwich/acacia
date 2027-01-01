use acacia_ecs::World;
use acacia_gpu::GpuTextureId;
use acacia_rhi::TextureDimension;

use crate::error::RenderGraphError;
use crate::frame_target::FRAME_TARGET_GRAPH_OUTPUT;
use crate::graph::RhiRenderGraph;
use crate::resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};
use crate::view_history::CurrentViewHistory;

use super::descriptors::{GraphBufferDesc, GraphTextureDesc, GraphTextureSize};
use super::handles::{RenderBufferHandle, RenderTextureHandle, next_graph_id};
use super::hooks::RenderGraphMaterialExecutor;
use super::pass_builders::{ComputePassBuilder, RasterPassBuilder, to_rhi_color, validate_color};

/// Script-safe per-view or per-frame render graph.
///
/// Features declare transient textures and buffers, import persistent GPU
/// resources or previous-frame history textures, and add raster or compute
/// passes that compile and execute natively.
pub struct RenderGraph {
    pub(crate) id: u32,
    pub(crate) rhi: RhiRenderGraph,
    pub(crate) history_textures: Vec<(String, GpuTextureId)>,
    pub(crate) material_executor: Option<RenderGraphMaterialExecutor>,
}

impl RenderGraph {
    pub(crate) fn from_rhi(rhi: RhiRenderGraph, world: Option<&World>) -> Self {
        let history_textures = world
            .and_then(|w| w.get_resource::<CurrentViewHistory>())
            .map(|history| history.textures_snapshot())
            .unwrap_or_default();
        let material_executor = world
            .and_then(|w| w.get_resource::<RenderGraphMaterialExecutor>())
            .map(|exec| exec.clone());
        Self {
            id: next_graph_id(),
            rhi,
            history_textures,
            material_executor,
        }
    }

    pub(crate) fn from_rhi_with_history(rhi: RhiRenderGraph, history_textures: Vec<(String, GpuTextureId)>) -> Self {
        Self {
            id: next_graph_id(),
            rhi,
            history_textures,
            material_executor: None,
        }
    }

    pub(crate) fn into_rhi(self) -> RhiRenderGraph {
        self.rhi
    }

    /// Handle to the active scene color texture (latest published scene color or `"hdr"`), if present.
    pub fn camera_color(&self) -> Option<RenderTextureHandle> {
        self.texture(self.rhi.scene_color())
    }

    /// Handle to the active camera depth texture (`"depth"`), if present.
    pub fn camera_depth(&self) -> Option<RenderTextureHandle> {
        self.texture("depth")
    }

    /// Handle to the active camera tone-mapped LDR texture (`"ldr"`), if present.
    pub fn camera_ldr(&self) -> Option<RenderTextureHandle> {
        self.texture("ldr")
    }

    /// Handle to the graph's final output texture (typically the frame target), if present.
    pub fn frame_output(&self) -> Option<RenderTextureHandle> {
        if let Some(id) = self.rhi.output
            && self.is_texture_resource(id)
        {
            return Some(RenderTextureHandle::new(self.id, id));
        }
        self.texture(FRAME_TARGET_GRAPH_OUTPUT)
    }

    /// Look up an existing texture in the graph by name.
    pub fn texture(&self, name: &str) -> Option<RenderTextureHandle> {
        let id = self.rhi.resource_id(name)?;
        self.is_texture_resource(id)
            .then_some(RenderTextureHandle::new(self.id, id))
    }

    pub(crate) fn buffer_handle(&self, name: &str) -> Option<RenderBufferHandle> {
        let id = self.rhi.resource_id(name)?;
        self.is_buffer_resource(id)
            .then_some(RenderBufferHandle::new(self.id, id))
    }

    /// Declare a transient graph-owned texture.
    pub fn create_texture(&mut self, desc: GraphTextureDesc) -> Result<RenderTextureHandle, RenderGraphError> {
        if desc.name().trim().is_empty() {
            return Err(RenderGraphError::InvalidTargetName {
                name: desc.name().to_owned(),
            });
        }
        if desc.mip_levels() == 0 {
            return Err(RenderGraphError::InvalidMipLevels { mip_levels: 0 });
        }
        if !matches!(desc.sample_count(), 1 | 2 | 4 | 8) {
            return Err(RenderGraphError::InvalidSampleCount {
                sample_count: desc.sample_count(),
            });
        }
        if desc.sample_count() > 1 && desc.mip_levels() > 1 {
            return Err(RenderGraphError::InvalidSampleCount {
                sample_count: desc.sample_count(),
            });
        }
        let default_clear_color = match desc.clear_color() {
            Some(color) => {
                validate_color(color)?;
                Some(to_rhi_color(color))
            }
            None => None,
        };
        let sizing = self.resolve_sizing(desc.size())?;
        let rhi_format = acacia_gpu::engine::texture_format_to_rhi(desc.format());
        let id = self.rhi.declare_virtual_resource(
            desc.name(),
            VirtualResourceDesc::Texture {
                format: rhi_format,
                sizing,
                dimension: TextureDimension::D2,
                depth_or_array_layers: 1,
                mip_levels: desc.mip_levels(),
                sample_count: (desc.sample_count() > 1).then_some(desc.sample_count()),
                default_clear_color,
            },
        )?;
        Ok(RenderTextureHandle::new(self.id, id))
    }

    /// Declare a transient graph-owned GPU buffer.
    pub fn create_buffer(&mut self, desc: GraphBufferDesc) -> Result<RenderBufferHandle, RenderGraphError> {
        if desc.name().trim().is_empty() {
            return Err(RenderGraphError::InvalidTargetName {
                name: desc.name().to_owned(),
            });
        }
        if desc.size() == 0 {
            return Err(RenderGraphError::InvalidSize { size: 0 });
        }
        if desc.usage().is_empty() {
            return Err(RenderGraphError::InvalidBufferUsage);
        }
        let id = self.rhi.declare_virtual_resource(
            desc.name(),
            VirtualResourceDesc::Buffer {
                usage: crate::engine::graph_buffer_usage_to_rhi(desc.usage()),
                size: desc.size(),
            },
        )?;
        Ok(RenderBufferHandle::new(self.id, id))
    }

    /// Import an external `RuntimeRenderTexture` (by raw handle bits) into the graph.
    ///
    /// Exposed to the C ABI and `acacia-rendering-script`'s
    /// `RenderGraphScriptExt` through `crate::engine::render_graph_import_texture`
    /// so scripts can only import an owned `RuntimeRenderTexture`.
    pub(crate) fn import_texture_raw(
        &mut self,
        name: &str,
        texture: u64,
    ) -> Result<RenderTextureHandle, RenderGraphError> {
        if name.trim().is_empty() {
            return Err(RenderGraphError::InvalidTargetName { name: name.to_owned() });
        }
        if texture == 0 {
            return Err(RenderGraphError::InvalidHandle);
        }
        let id = self.rhi.declare_virtual_resource(
            name,
            VirtualResourceDesc::PendingRuntimeRenderTexture { handle_bits: texture },
        )?;
        Ok(RenderTextureHandle::new(self.id, id))
    }

    /// Import an external `ComputeBuffer` (by raw handle bits) into the graph.
    ///
    /// Exposed to the C ABI through `crate::engine::render_graph_import_buffer`
    /// so scripts never pass raw buffer handles directly.
    pub(crate) fn import_buffer_raw(
        &mut self,
        name: &str,
        buffer: u64,
    ) -> Result<RenderBufferHandle, RenderGraphError> {
        if name.trim().is_empty() {
            return Err(RenderGraphError::InvalidTargetName { name: name.to_owned() });
        }
        if buffer == 0 {
            return Err(RenderGraphError::InvalidHandle);
        }
        let id = self
            .rhi
            .declare_virtual_resource(name, VirtualResourceDesc::PendingComputeBuffer { handle_bits: buffer })?;
        Ok(RenderBufferHandle::new(self.id, id))
    }

    /// Look up and import a texture kept by the previous frame under `name`.
    ///
    /// Returns `Ok(None)` when no history exists for `name` (such as on the
    /// first frame or after a camera cut or resize).
    pub fn read_history(&mut self, name: &str) -> Result<Option<RenderTextureHandle>, RenderGraphError> {
        if name.trim().is_empty() {
            return Err(RenderGraphError::InvalidTargetName { name: name.to_owned() });
        }
        let Some(gpu_texture) = self
            .history_textures
            .iter()
            .find(|(kept, _)| kept == name)
            .map(|&(_, tex)| tex)
        else {
            return Ok(None);
        };
        let internal_name = format!("__history_{name}");
        let id = if let Some(existing) = self.rhi.resource_id(&internal_name) {
            existing
        } else {
            self.rhi.try_import_texture(&internal_name, gpu_texture)?
        };
        Ok(Some(RenderTextureHandle::new(self.id, id)))
    }

    /// Retain graph-owned `texture` after execution so the next frame can read
    /// it via [`Self::read_history`] under `name`.
    pub fn keep_history(&mut self, name: &str, texture: RenderTextureHandle) -> Result<(), RenderGraphError> {
        if name.trim().is_empty() {
            return Err(RenderGraphError::InvalidTargetName { name: name.to_owned() });
        }
        let id = self.validate_texture_handle(texture)?;
        self.rhi.keep_texture_as(name, id)
    }

    /// Publish `texture` as the latest scene color returned by [`Self::camera_color`].
    pub fn publish_scene_color(&mut self, texture: RenderTextureHandle) -> Result<(), RenderGraphError> {
        let id = self.validate_color_texture_handle(texture)?;
        self.rhi.scene_color = Some(id);
        Ok(())
    }

    /// Add a raster pass to the graph. If `setup` returns an error, all pass
    /// state added by the call is rolled back.
    pub fn add_raster_pass(
        &mut self,
        name: &str,
        setup: impl FnOnce(&mut RasterPassBuilder<'_>) -> Result<(), RenderGraphError>,
    ) -> Result<(), RenderGraphError> {
        if name.trim().is_empty() {
            return Err(RenderGraphError::InvalidTargetName { name: name.to_owned() });
        }
        let rollback = self.rhi.capture_rollback();
        let mut builder = RasterPassBuilder::new(self, name.to_owned());
        let result = setup(&mut builder).and_then(|()| builder.commit());
        if let Err(error) = result {
            self.rhi.rollback_to(rollback);
            return Err(error);
        }
        Ok(())
    }

    /// Add a compute pass to the graph. If `setup` returns an error, all pass
    /// state added by the call is rolled back.
    pub fn add_compute_pass(
        &mut self,
        name: &str,
        setup: impl FnOnce(&mut ComputePassBuilder<'_>) -> Result<(), RenderGraphError>,
    ) -> Result<(), RenderGraphError> {
        if name.trim().is_empty() {
            return Err(RenderGraphError::InvalidTargetName { name: name.to_owned() });
        }
        let rollback = self.rhi.capture_rollback();
        let mut builder = ComputePassBuilder::new(self, name.to_owned());
        let result = setup(&mut builder).and_then(|()| builder.commit());
        if let Err(error) = result {
            self.rhi.rollback_to(rollback);
            return Err(error);
        }
        Ok(())
    }

    fn resolve_sizing(&self, size: GraphTextureSize) -> Result<ResourceSizing, RenderGraphError> {
        match size {
            GraphTextureSize::ViewportRelative { scale } => {
                if !scale.is_finite() || scale <= 0.0 {
                    return Err(RenderGraphError::InvalidScale { scale });
                }
                Ok(ResourceSizing::ViewportRelative(scale))
            }
            GraphTextureSize::OutputRelative { scale } => {
                if !scale.is_finite() || scale <= 0.0 {
                    return Err(RenderGraphError::InvalidScale { scale });
                }
                Ok(ResourceSizing::OutputRelative(scale))
            }
            GraphTextureSize::Matching { reference, scale } => {
                if !scale.is_finite() || scale <= 0.0 {
                    return Err(RenderGraphError::InvalidScale { scale });
                }
                let resource = self.validate_texture_handle(reference)?;
                Ok(ResourceSizing::Matching { resource, scale })
            }
            GraphTextureSize::Fixed { width, height } => {
                if width == 0 || height == 0 {
                    return Err(RenderGraphError::InvalidDimensions { width, height });
                }
                Ok(ResourceSizing::Fixed { width, height })
            }
        }
    }

    fn is_texture_resource(&self, id: VirtualResourceId) -> bool {
        self.rhi.resources.get(id.0 as usize).is_some_and(|res| {
            matches!(
                res.desc,
                VirtualResourceDesc::Texture { .. }
                    | VirtualResourceDesc::ImportedTexture { .. }
                    | VirtualResourceDesc::PendingRuntimeRenderTexture { .. }
            )
        })
    }

    fn is_buffer_resource(&self, id: VirtualResourceId) -> bool {
        self.rhi.resources.get(id.0 as usize).is_some_and(|res| {
            matches!(
                res.desc,
                VirtualResourceDesc::Buffer { .. }
                    | VirtualResourceDesc::ImportedBuffer { .. }
                    | VirtualResourceDesc::ImportedGpuBuffer { .. }
                    | VirtualResourceDesc::PendingComputeBuffer { .. }
            )
        })
    }

    pub(crate) fn validate_texture_handle(
        &self,
        handle: RenderTextureHandle,
    ) -> Result<VirtualResourceId, RenderGraphError> {
        if !handle.is_valid() || handle.graph_id != self.id {
            return Err(RenderGraphError::InvalidHandle);
        }
        let id = handle.virtual_id();
        let Some(resource) = self.rhi.resources.get(id.0 as usize) else {
            return Err(RenderGraphError::InvalidHandle);
        };
        if !self.is_texture_resource(id) {
            return Err(RenderGraphError::ResourceNotTexture(resource.name.clone()));
        }
        Ok(id)
    }

    pub(crate) fn validate_color_texture_handle(
        &self,
        handle: RenderTextureHandle,
    ) -> Result<VirtualResourceId, RenderGraphError> {
        let id = self.validate_texture_handle(handle)?;
        let resource = &self.rhi.resources[id.0 as usize];
        if let VirtualResourceDesc::Texture { format, .. } = resource.desc
            && format.has_depth_aspect()
        {
            return Err(RenderGraphError::IncompatibleTarget {
                target: resource.name.clone(),
                reason: "depth texture cannot be used as a color attachment or color source",
            });
        }
        Ok(id)
    }

    pub(crate) fn validate_depth_texture_handle(
        &self,
        handle: RenderTextureHandle,
    ) -> Result<VirtualResourceId, RenderGraphError> {
        let id = self.validate_texture_handle(handle)?;
        let resource = &self.rhi.resources[id.0 as usize];
        if let VirtualResourceDesc::Texture { format, .. } = resource.desc
            && !format.has_depth_aspect()
        {
            return Err(RenderGraphError::IncompatibleTarget {
                target: resource.name.clone(),
                reason: "color texture cannot be used as a depth attachment",
            });
        }
        Ok(id)
    }

    pub(crate) fn validate_buffer_handle(
        &self,
        handle: RenderBufferHandle,
    ) -> Result<VirtualResourceId, RenderGraphError> {
        if !handle.is_valid() || handle.graph_id != self.id {
            return Err(RenderGraphError::InvalidHandle);
        }
        let id = handle.virtual_id();
        let Some(resource) = self.rhi.resources.get(id.0 as usize) else {
            return Err(RenderGraphError::InvalidHandle);
        };
        if !self.is_buffer_resource(id) {
            return Err(RenderGraphError::ResourceNotBuffer(resource.name.clone()));
        }
        Ok(id)
    }
}
