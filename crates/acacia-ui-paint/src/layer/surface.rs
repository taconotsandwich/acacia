//! The pool the isolated layers of a frame draw into.
//!
//! A surface is not owned by the layer that asked for it. Layers come and go as
//! a document animates, and a texture allocated per layer per frame would be an
//! allocation per effect per frame. They are pooled by the size they were
//! allocated at instead, handed out for one frame and handed back at the end of
//! it.
//!
//! What a slot holds, it holds all of: its texture, the view of it and the bind
//! groups that sample it are one value, allocated together and dropped
//! together. A bind group outliving the texture it names is what that rules
//! out -- there is nowhere for one to be kept.
//!
//! Reuse and retirement are decided without a device. A slot is taken, aged and
//! dropped by [`UiLayerSurfaces`] on its own; [`UiLayerSurfaces::realize`] is
//! the only place that touches the GPU, and it runs once the pipeline a surface
//! is composited through is known.

use acacia_ecs::Resource;

use crate::instance::UiImageSampler;
use crate::pipeline::UiPipelineRes;

/// Names one slot of [`UiLayerSurfaces`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UiLayerSurfaceId(u32);

impl UiLayerSurfaceId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// The granularity a surface is allocated at.
///
/// A layer's bounds move by a pixel as it animates, and a pool keyed by the
/// exact size would allocate again on every one of those. Rounding up to a
/// block means a resizing layer keeps its surface until it crosses a block
/// boundary, at the cost of the margin between the two.
const SURFACE_BLOCK: u32 = 64;

/// The size a surface is allocated at to hold `width` by `height` pixels.
pub fn padded_surface_size(width: u32, height: u32) -> (u32, u32) {
    (padded_extent(width), padded_extent(height))
}

fn padded_extent(extent: u32) -> u32 {
    extent.max(1).div_ceil(SURFACE_BLOCK) * SURFACE_BLOCK
}

/// Everything one slot owns on the device.
struct LayerSurfaceGpu {
    texture: acacia_gpu::api::Texture,
    view: acacia_gpu::api::TextureView,
    /// One bind group per sampler policy, indexed by [`UiImageSampler::index`],
    /// exactly as an image source's are. A layer is composited through the
    /// image pipeline, so it binds the way an image does.
    bind_groups: [acacia_gpu::api::BindGroup; 2],
}

struct SurfaceSlot {
    size: (u32, u32),
    format: acacia_gpu::api::TextureFormat,
    /// How many finished frames in a row took nothing from this slot.
    idle: u32,
    /// Whether a layer holds it in the frame being built.
    taken: bool,
    gpu: Option<LayerSurfaceGpu>,
}

/// Every offscreen surface the frame's isolated layers draw into.
pub struct UiLayerSurfaces {
    /// The slots, live and retired. A retired slot leaves its index behind so
    /// the ids of the surfaces around it do not move.
    slots: Vec<Option<SurfaceSlot>>,
}

impl UiLayerSurfaces {
    pub fn new() -> Self {
        Self { slots: Vec::new() }
    }

    /// Start a frame: age the frame that just ended, drop every slot it has
    /// gone unused through for more than `max_idle` frames in a row, and hand
    /// back what is left.
    ///
    /// Dropping a slot drops its texture, its view and the bind groups naming
    /// that view together, because they are one value. Nothing survives a
    /// retirement to be bound against a texture that is gone.
    pub fn begin_frame(&mut self, max_idle: u32) {
        for slot in &mut self.slots {
            let Some(entry) = slot.as_mut() else {
                continue;
            };
            entry.idle = if entry.taken {
                0
            } else {
                entry.idle.saturating_add(1)
            };
            if entry.idle > max_idle {
                *slot = None;
                continue;
            }
            entry.taken = false;
        }
    }

    /// Take a surface for a layer needing `width` by `height` pixels.
    ///
    /// The slot is not allocated on the device here: [`Self::realize`] does
    /// that. A frame therefore decides which surfaces it reuses and which it
    /// retires in a world with no device at all.
    pub fn acquire(
        &mut self,
        width: u32,
        height: u32,
        format: acacia_gpu::api::TextureFormat,
    ) -> UiLayerSurfaceId {
        let size = padded_surface_size(width, height);
        let spare = self.slots.iter().position(|slot| {
            slot.as_ref()
                .is_some_and(|slot| !slot.taken && slot.size == size && slot.format == format)
        });
        if let Some(index) = spare {
            let slot = self.slots[index]
                .as_mut()
                .expect("the spare slot was just matched");
            slot.taken = true;
            return UiLayerSurfaceId(index as u32);
        }

        let slot = SurfaceSlot {
            size,
            format,
            idle: 0,
            taken: true,
            gpu: None,
        };
        match self.slots.iter().position(Option::is_none) {
            Some(index) => {
                self.slots[index] = Some(slot);
                UiLayerSurfaceId(index as u32)
            }
            None => {
                self.slots.push(Some(slot));
                UiLayerSurfaceId((self.slots.len() - 1) as u32)
            }
        }
    }

    /// Give `surface` its texture, the view of it and the bind groups that
    /// sample it, if it has none yet.
    ///
    /// A surface is a render attachment and a sampled texture at once: the
    /// layer draws into it and whatever composites the layer reads it back.
    pub fn realize(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        surface: UiLayerSurfaceId,
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(slot) = self.slots.get(surface.index()).and_then(Option::as_ref) else {
            return Ok(());
        };
        if slot.gpu.is_some() {
            return Ok(());
        }
        let (width, height) = slot.size;
        let texture = gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
            label: Some("ui_layer_surface"),
            size: acacia_gpu::api::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
            format: slot.format,
            usage: acacia_gpu::api::TextureUsages::RENDER_ATTACHMENT
                | acacia_gpu::api::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })?;
        let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor::default());
        let bind_groups = crate::gpu_buffers::images::image_source_bind_groups(
            gpu,
            pipeline_res,
            &view,
            "ui_layer_surface_bg",
        )?;
        if let Some(slot) = self.slots[surface.index()].as_mut() {
            slot.gpu = Some(LayerSurfaceGpu {
                texture,
                view,
                bind_groups,
            });
        }
        Ok(())
    }

    /// Drop every surface, whether a layer is holding it or not.
    ///
    /// A bind group is only valid for the layout it was created from, and
    /// `UiPipelineRes` is rebuilt whenever the render target format changes, so
    /// a pipeline swap ends every surface the pool is holding rather than
    /// leaving groups behind that name a layout that is gone.
    pub fn clear(&mut self) {
        self.slots.clear();
    }

    /// The padded size `surface` was allocated at.
    pub fn size(&self, surface: UiLayerSurfaceId) -> Option<(u32, u32)> {
        self.slot(surface).map(|slot| slot.size)
    }

    pub fn format(&self, surface: UiLayerSurfaceId) -> Option<acacia_gpu::api::TextureFormat> {
        self.slot(surface).map(|slot| slot.format)
    }

    /// Whether a layer is holding `surface` in the frame being built.
    pub fn is_taken(&self, surface: UiLayerSurfaceId) -> bool {
        self.slot(surface).is_some_and(|slot| slot.taken)
    }

    /// Whether `surface` has its texture yet.
    pub fn is_realized(&self, surface: UiLayerSurfaceId) -> bool {
        self.slot(surface).is_some_and(|slot| slot.gpu.is_some())
    }

    /// How many surfaces the pool is holding, taken and spare alike.
    pub fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many surfaces the frame being built has taken.
    pub fn taken_count(&self) -> usize {
        self.slots
            .iter()
            .filter(|slot| slot.as_ref().is_some_and(|slot| slot.taken))
            .count()
    }

    /// What a layer draws into.
    pub fn view(&self, surface: UiLayerSurfaceId) -> Option<&acacia_gpu::api::TextureView> {
        self.slot(surface)
            .and_then(|slot| slot.gpu.as_ref())
            .map(|gpu| &gpu.view)
    }

    pub fn texture(&self, surface: UiLayerSurfaceId) -> Option<&acacia_gpu::api::Texture> {
        self.slot(surface)
            .and_then(|slot| slot.gpu.as_ref())
            .map(|gpu| &gpu.texture)
    }

    /// What whatever composites the layer binds to read it back.
    pub fn bind_group(
        &self,
        surface: UiLayerSurfaceId,
        sampler: UiImageSampler,
    ) -> Option<&acacia_gpu::api::BindGroup> {
        self.slot(surface)
            .and_then(|slot| slot.gpu.as_ref())
            .map(|gpu| &gpu.bind_groups[sampler.index()])
    }

    fn slot(&self, surface: UiLayerSurfaceId) -> Option<&SurfaceSlot> {
        self.slots.get(surface.index()).and_then(Option::as_ref)
    }
}

impl Default for UiLayerSurfaces {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for UiLayerSurfaces {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for UiLayerSurfaces {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for UiLayerSurfaces {}
