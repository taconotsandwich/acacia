use acacia_editor::play::frame_ring::{FrameFormat, FrameRing};
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_gpu::api::TexelCopyTextureInfo;
use acacia_gpu::{
    texture_exchange, Extent3d, GpuDevice, Origin3d, TexelCopyBufferLayout, TextureAspect,
    TextureConsumer, TextureExchangeDescriptor, TextureFormat, TextureProducer, TextureStore,
    TextureUsages, MAX_TEXTURE_EXCHANGE_SLOTS,
};
use acacia_render::frame_target::FrameTarget;

use super::ViewportRenderer;
use crate::viewport_contract::{Presentation, PublishedSurface};

/// The textures a renderer publishes its frames into.
pub(super) struct TexturePresentation {
    producer: TextureProducer,
    consumer: TextureConsumer,
    /// The generation of the ring and the sequence of the frame in it that
    /// was published last, while that frame is the one shown.
    ring_frame: Option<(u64, u64)>,
}

impl TexturePresentation {
    fn new(gpu: &GpuDevice, format: TextureFormat) -> Self {
        let (producer, consumer) = texture_exchange(
            gpu,
            TextureExchangeDescriptor {
                label: "editor_viewport_presentation",
                format,
                // The usages of the frame target the slots stand in for, and
                // the upload of a frame a play session presented.
                usage: TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::COPY_SRC
                    | TextureUsages::COPY_DST,
                // One shown, one the UI may still sample, one rendered.
                slots: MAX_TEXTURE_EXCHANGE_SLOTS,
            },
        );
        Self {
            producer,
            consumer,
            ring_frame: None,
        }
    }
}

impl ViewportRenderer {
    /// Render one frame of `surface` into a texture the UI samples and
    /// publish it, without reading it back. The UI keeps the frame published
    /// before until this one is, across a resize too.
    pub fn present(&mut self, surface: ViewportSurfaceKind) -> Presentation {
        if !self.gpu_ready() {
            return Presentation::Unavailable;
        }
        let (width, height, format) = (self.width, self.height, self.target.format);
        if self.presentation.is_none() {
            let Some(gpu) = self
                .app
                .world
                .get_resource::<GpuDevice>()
                .map(|gpu| gpu.clone())
            else {
                return Presentation::Unavailable;
            };
            self.presentation = Some(TexturePresentation::new(&gpu, format));
        }
        let presentation = self
            .presentation
            .as_mut()
            .expect("presentation was just made");
        let slot = match presentation.producer.acquire(width, height) {
            Ok(Some(slot)) => slot,
            Ok(None) => return Presentation::Busy,
            Err(error) => {
                tracing::warn!(target: "viewport", "failed to acquire a presentation texture: {error}");
                return Presentation::Unavailable;
            }
        };
        let size = Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let textures = self.app.world.resource_mut::<TextureStore>();
        let texture = textures.import_external(slot.texture(), format, size, 1);
        let target = FrameTarget::imported(self.target.kind, texture, width, height, format);
        let rendered = self.render_to_target(surface, target);
        let _ = self
            .app
            .world
            .resource_mut::<TextureStore>()
            .remove_imported(texture);
        if rendered.is_err() {
            return Presentation::Unavailable;
        }
        let presentation = self
            .presentation
            .as_mut()
            .expect("presentation was made above");
        presentation.producer.publish(slot);
        presentation.ring_frame = None;
        let frames = presentation.consumer.clone();
        let overlay = match surface {
            ViewportSurfaceKind::EditorWorld => self.authoring_overlay(),
            ViewportSurfaceKind::RuntimeGameView => None,
        };
        Presentation::Published(PublishedSurface {
            kind: surface,
            width,
            height,
            frames,
            overlay,
        })
    }

    /// Publish the newest frame a play session presented into `ring`, as the
    /// session drew it, when it is newer than the frame shown. The renderer
    /// draws nothing for it.
    pub fn present_ring_frame(&mut self, ring: &FrameRing) -> Presentation {
        let format = match ring.format() {
            FrameFormat::Rgba8UnormSrgb => TextureFormat::Rgba8UnormSrgb,
        };
        if !self.gpu_ready() || format != self.target.format {
            return Presentation::Unavailable;
        }
        let Some(gpu) = self
            .app
            .world
            .get_resource::<GpuDevice>()
            .map(|gpu| gpu.clone())
        else {
            return Presentation::Unavailable;
        };
        let presentation = self
            .presentation
            .get_or_insert_with(|| TexturePresentation::new(&gpu, format));
        let shown = match presentation.ring_frame {
            Some((generation, sequence)) if generation == ring.generation() => sequence,
            _ => 0,
        };
        if ring.newest_sequence() <= shown {
            return Presentation::Unavailable;
        }
        let (width, height) = (ring.width(), ring.height());
        // A slot first: a frame read from the ring leaves it.
        let slot = match presentation.producer.acquire(width, height) {
            Ok(Some(slot)) => slot,
            Ok(None) => return Presentation::Busy,
            Err(error) => {
                tracing::warn!(target: "viewport", "failed to acquire a presentation texture: {error}");
                return Presentation::Unavailable;
            }
        };
        let Some(frame) = ring.begin_read(shown) else {
            return Presentation::Unavailable;
        };
        let uploaded = gpu.write_texture(
            TexelCopyTextureInfo {
                texture: slot.texture(),
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            frame.bytes(),
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ring.row_stride()),
                rows_per_image: Some(height),
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let sequence = frame.sequence();
        drop(frame);
        if let Err(error) = uploaded {
            tracing::warn!(target: "viewport", "failed to upload a presented frame: {error}");
            return Presentation::Unavailable;
        }
        presentation.producer.publish(slot);
        presentation.ring_frame = Some((ring.generation(), sequence));
        Presentation::Published(PublishedSurface {
            kind: ViewportSurfaceKind::RuntimeGameView,
            width,
            height,
            frames: presentation.consumer.clone(),
            overlay: None,
        })
    }

    /// Whether the frame shown is one a play session presented into `ring`.
    pub fn shows_ring_frame(&self, ring: &FrameRing) -> bool {
        self.presentation
            .as_ref()
            .and_then(|presentation| presentation.ring_frame)
            .is_some_and(|(generation, _)| generation == ring.generation())
    }

    /// Read back the frame shown, as the UI samples it.
    pub fn read_presented_frame(&self) -> Result<(Vec<u8>, u32, u32), String> {
        let presentation = self.presentation.as_ref();
        let Some(frame) = presentation.and_then(|presentation| presentation.consumer.latest())
        else {
            return Err("the view has shown no frame".to_string());
        };
        let Some(gpu) = self
            .app
            .world
            .get_resource::<GpuDevice>()
            .map(|gpu| gpu.clone())
        else {
            return Err("the view has no GPU device".to_string());
        };
        let row = frame.width as usize * 4;
        let mut pixels = vec![0; row * frame.height as usize];
        let read = pollster::block_on(acacia_gpu::read_texture_rgba8_into(
            &gpu,
            &frame.texture,
            frame.width,
            frame.height,
            &mut pixels,
            row,
        ));
        // The readback waited for its copy, so the frame is sampled once it
        // returns, and its slot can take frames again.
        if let (Some(presentation), Ok(Some(done))) = (
            presentation,
            gpu.poll().map(|progress| progress.latest_completed),
        ) {
            presentation.consumer.mark_sampled(frame.generation, done);
        }
        read.map_err(|error| format!("game view readback failed: {error}"))?;
        Ok((pixels, frame.width, frame.height))
    }

    /// Free every presentation texture except the one shown, for a surface
    /// that is hidden.
    pub fn trim_presentation(&mut self) {
        if let Some(presentation) = &mut self.presentation {
            presentation.producer.trim();
        }
    }
}
