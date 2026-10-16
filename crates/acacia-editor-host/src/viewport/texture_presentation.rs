use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_gpu::{
    texture_exchange, Extent3d, GpuDevice, TextureConsumer, TextureExchangeDescriptor,
    TextureFormat, TextureProducer, TextureStore, TextureUsages, MAX_TEXTURE_EXCHANGE_SLOTS,
};
use acacia_render::frame_target::FrameTarget;

use super::ViewportRenderer;
use crate::viewport_contract::{Presentation, PublishedSurface};

/// The textures a renderer publishes its frames into.
pub(super) struct TexturePresentation {
    producer: TextureProducer,
    consumer: TextureConsumer,
}

impl TexturePresentation {
    fn new(gpu: &GpuDevice, format: TextureFormat) -> Self {
        let (producer, consumer) = texture_exchange(
            gpu,
            TextureExchangeDescriptor {
                label: "editor_viewport_presentation",
                format,
                // The usages of the frame target the slots stand in for.
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
                // One shown, one the UI may still sample, one rendered.
                slots: MAX_TEXTURE_EXCHANGE_SLOTS,
            },
        );
        Self { producer, consumer }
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

    /// Free every presentation texture except the one shown, for a surface
    /// that is hidden.
    pub fn trim_presentation(&mut self) {
        if let Some(presentation) = &mut self.presentation {
            presentation.producer.trim();
        }
    }
}
