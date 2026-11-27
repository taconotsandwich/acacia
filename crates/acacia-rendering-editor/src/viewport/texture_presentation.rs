use std::sync::{Arc, Mutex, PoisonError};

use acacia_editor::play::FrameDescriptor;
use acacia_editor::play::frame_ring::{FrameRing, FrameStorage};
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_gpu::api::TexelCopyTextureInfo;
use acacia_gpu::{
    Extent3d, GpuDevice, MAX_TEXTURE_EXCHANGE_SLOTS, Origin3d, TexelCopyBufferLayout,
    TextureAspect, TextureConsumer, TextureExchangeDescriptor, TextureFormat, TextureProducer,
    TextureStore, TextureUsages, texture_exchange,
};
use acacia_render::frame_target::FrameTarget;

use super::ViewportRenderer;
use super::frame_slots::{SharedSlots, SlotTextures};
use acacia_editor_host::viewport_contract::{Presentation, PublishedSurface};

/// The exchange holding the frame a renderer showed last, which the UI
/// samples. The renderer moves to another exchange when it shows a frame a
/// play session drew in its own textures, so the UI asks for the exchange
/// each time it is told of a new frame.
#[derive(Clone, Default)]
pub struct PublishedFrames(Arc<Mutex<Option<TextureConsumer>>>);

impl PublishedFrames {
    /// The exchange holding the frame shown, once a frame was.
    pub fn consumer(&self) -> Option<TextureConsumer> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn show(&self, consumer: &TextureConsumer) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(consumer.clone());
    }
}

/// The textures a renderer publishes its frames into.
pub(super) struct TexturePresentation {
    producer: TextureProducer,
    consumer: TextureConsumer,
    /// The generation of the ring and the sequence of the frame in it that
    /// was published last, while that frame is the one shown.
    ring_frame: Option<(FrameDescriptor, u64)>,
    /// The exchange over the slot textures of the ring on the GPU shown
    /// last, which publishes the session's frames where they landed.
    shared: Option<SharedSlots>,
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
            shared: None,
        }
    }

    /// The sequence of the frame of `ring` shown, or 0 when the frame shown
    /// is not one of `ring`'s.
    fn shown_sequence(&self, ring: &FrameRing) -> u64 {
        match self.ring_frame {
            Some((descriptor, sequence)) if descriptor == ring.descriptor() => sequence,
            _ => 0,
        }
    }

    /// The exchange holding the frame shown.
    fn shown_frames(&self) -> &TextureConsumer {
        match (&self.shared, self.ring_frame) {
            (Some(shared), Some((descriptor, _))) if shared.descriptor() == descriptor => {
                shared.consumer()
            }
            _ => &self.consumer,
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
        // The slot textures of a ring no session presents into any more go,
        // once the UI samples them no more.
        presentation.shared = None;
        self.published.show(&presentation.consumer);
        let overlay = match surface {
            ViewportSurfaceKind::EditorWorld => self.authoring_overlay(),
            ViewportSurfaceKind::RuntimeGameView => None,
        };
        Presentation::Published(PublishedSurface {
            kind: surface,
            width,
            height,
            overlay,
        })
    }

    /// Publish the newest frame a play session presented into `ring`, as the
    /// session drew it, when it is newer than the frame shown. The renderer
    /// draws nothing for it. A ring that keeps its frames on the GPU is
    /// shown from the textures this renderer's exporter made for its slots.
    pub fn present_ring_frame(&mut self, ring: &FrameRing) -> Presentation {
        let format = ring.descriptor().texture_format();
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
        let shown = presentation.shown_sequence(ring);
        let textures = self.exported_slots.for_ring(ring.descriptor());
        if ring.storage() == FrameStorage::Gpu {
            return present_shared_frame(
                presentation,
                &self.published,
                &gpu,
                ring,
                textures.as_deref(),
                shown,
            );
        }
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
        presentation.ring_frame = Some((ring.descriptor(), sequence));
        self.published.show(&presentation.consumer);
        Presentation::Published(PublishedSurface {
            kind: ViewportSurfaceKind::RuntimeGameView,
            width,
            height,
            overlay: None,
        })
    }

    /// The exchange holding the frame this renderer showed last, for the UI
    /// to sample.
    pub fn published_frames(&self) -> PublishedFrames {
        self.published.clone()
    }

    /// Publish the frames this renderer shows through `frames`, which the UI
    /// already holds.
    pub fn publish_frames_to(&mut self, frames: PublishedFrames) {
        self.published = frames;
    }

    /// Whether the frame shown is one a play session presented into `ring`.
    pub fn shows_ring_frame(&self, ring: &FrameRing) -> bool {
        self.presentation
            .as_ref()
            .and_then(|presentation| presentation.ring_frame)
            .is_some_and(|(descriptor, _)| descriptor == ring.descriptor())
    }

    /// Read back the frame shown, as the UI samples it.
    pub fn read_presented_frame(&self) -> Result<(Vec<u8>, u32, u32), String> {
        let frames = self
            .presentation
            .as_ref()
            .map(TexturePresentation::shown_frames);
        let Some(frame) = frames.and_then(TextureConsumer::latest) else {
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
        if let (Some(frames), Ok(Some(done))) =
            (frames, gpu.poll().map(|progress| progress.latest_completed))
        {
            frames.mark_sampled(frame.generation, done);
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

/// Publish the newest frame the session copied into a slot of `ring`, in
/// the slot's texture, when it is newer than the frame `shown`.
fn present_shared_frame(
    presentation: &mut TexturePresentation,
    published: &PublishedFrames,
    gpu: &GpuDevice,
    ring: &FrameRing,
    textures: Option<&SlotTextures>,
    shown: u64,
) -> Presentation {
    let descriptor = ring.descriptor();
    if presentation
        .shared
        .as_ref()
        .is_none_or(|shared| shared.descriptor() != descriptor)
    {
        let Some(textures) = textures else {
            return Presentation::Unavailable;
        };
        let Some(shared) = SharedSlots::new(gpu, descriptor, textures) else {
            return Presentation::Unavailable;
        };
        presentation.shared = Some(shared);
    }
    let shared = presentation
        .shared
        .as_mut()
        .expect("the ring's slots were taken above");
    match shared.publish_newest(ring, shown) {
        Ok(Some(sequence)) => {
            presentation.ring_frame = Some((descriptor, sequence));
            published.show(shared.consumer());
            Presentation::Published(PublishedSurface {
                kind: ViewportSurfaceKind::RuntimeGameView,
                width: ring.width(),
                height: ring.height(),
                overlay: None,
            })
        }
        Ok(None) => Presentation::Unavailable,
        Err(error) => {
            tracing::warn!(target: "viewport", "failed to show a frame of the play session: {error}");
            Presentation::Unavailable
        }
    }
}
