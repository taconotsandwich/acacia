//! Images a script hands an element at run time.
//!
//! A render texture a camera draws into is shown where the element's image
//! goes. The element presents it as a dynamic image source, the way a package
//! element presents its frames: the document is not written, and the node
//! draws whatever the source delivered last.
//!
//! Paint never samples the render texture itself. Once a frame, before paint,
//! the texture is copied into a small exchange and paint samples the latest
//! copy. A camera therefore draws into its target while paint samples the
//! frame before, and a canvas can show the very texture it is drawn into.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyTextureInfo, Texture};
use acacia_gpu::{
    Extent3d, GpuDevice, Handle, Origin3d, RenderTexture, RenderTextureRegistry, TextureAspect,
    TextureConsumer, TextureExchangeDescriptor, TextureFormat, TextureProducer, TextureStore,
    TextureUsages, texture_exchange,
};
use acacia_ui_paint::{
    UiDynamicFrame, UiDynamicFramePayload, UiDynamicFrameSink, UiDynamicImageSources,
    UiDynamicSourceFormat, UiDynamicSourceId, UiDynamicTextureFrame,
};

use crate::UiElementId;
use crate::mounted::{UiDocumentStore, UiHandleRefusal};

/// The format paint samples a copy in: the color format of a render texture
/// made with the default format.
const IMAGE_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

/// One shown, one still sampled by the frame before, one being copied into.
const EXCHANGE: TextureExchangeDescriptor = TextureExchangeDescriptor {
    label: "ui element image",
    format: IMAGE_FORMAT,
    usage: TextureUsages::COPY_DST,
    slots: 3,
};

/// What an element can be handed to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiElementImage {
    /// A render texture, by the raw bits of its handle in the
    /// [`RenderTextureRegistry`].
    RenderTexture(u64),
}

/// Why an element was not handed an image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiElementImageRefusal {
    /// The canvas has no mount, or the handle names no element of it.
    Handle(UiHandleRefusal),
    /// No render texture is registered under the handle.
    UnknownRenderTexture,
    /// The render texture's color target is one paint cannot show: only the
    /// default 8-bit sRGB format, with one sample, is.
    UnsupportedFormat,
    /// The element already shows an image something else attached, such as
    /// the package that owns it.
    AlreadyAttached,
}

impl From<UiHandleRefusal> for UiElementImageRefusal {
    fn from(refusal: UiHandleRefusal) -> Self {
        Self::Handle(refusal)
    }
}

impl std::fmt::Display for UiElementImageRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Handle(refusal) => write!(f, "the handle names no live element: {refusal:?}"),
            Self::UnknownRenderTexture => write!(f, "no render texture has this handle"),
            Self::UnsupportedFormat => write!(
                f,
                "only a render texture in the default format with one sample can be shown"
            ),
            Self::AlreadyAttached => write!(f, "this element already shows an attached image"),
        }
    }
}

/// One element showing an image, and the exchange its copies go through.
struct Shown {
    source: UiDynamicSourceId,
    image: UiElementImage,
    exchange: Option<(TextureProducer, TextureConsumer)>,
    /// The revision of the copy published last, or zero before the first.
    revision: u64,
}

/// A canvas and the slot and generation of one of its elements.
type ElementKey = (Entity, u64, u32);

fn element_key(canvas: Entity, element: UiElementId) -> ElementKey {
    (canvas, element.slot, element.generation)
}

/// The elements scripts handed an image, by canvas and element.
#[derive(Default)]
pub struct UiElementImages {
    shown: HashMap<ElementKey, Shown>,
    /// Every copy gets the next revision, so a source never offers paint an
    /// earlier revision than one it uploaded.
    revision: u64,
}

impl Resource for UiElementImages {}

impl UiElementImages {
    pub fn new() -> Self {
        Self::default()
    }

    /// How many elements show an image.
    pub fn len(&self) -> usize {
        self.shown.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    /// The image `element` of `canvas` was handed, while it still shows it.
    pub fn image(&self, canvas: Entity, element: UiElementId) -> Option<UiElementImage> {
        self.shown
            .get(&element_key(canvas, element))
            .map(|shown| shown.image)
    }
}

/// Show `image` in `element` of `canvas`, or with `None` stop showing the one
/// it was handed.
///
/// The element draws the image where its image goes, scaled into its box the
/// way any image is. Handing it another image replaces the one it shows;
/// clearing an element that was handed nothing does nothing. An element whose
/// image something else attached refuses, and so does a render texture paint
/// cannot show.
pub fn set_element_image(
    world: &mut World,
    canvas: Entity,
    element: UiElementId,
    image: Option<UiElementImage>,
) -> Result<(), UiElementImageRefusal> {
    if let Some(UiElementImage::RenderTexture(bits)) = image {
        let targets = world.get_resource::<RenderTextureRegistry>();
        let target = targets
            .as_deref()
            .and_then(|targets| targets.get(Handle::<RenderTexture>::from_bits(bits)))
            .ok_or(UiElementImageRefusal::UnknownRenderTexture)?;
        if target.format.color_format() != IMAGE_FORMAT || target.sample_count != 1 {
            return Err(UiElementImageRefusal::UnsupportedFormat);
        }
    }
    if !world.resources().contains::<UiDynamicImageSources>() {
        world.insert_resource(UiDynamicImageSources::new());
    }
    if !world.resources().contains::<UiElementImages>() {
        world.insert_resource(UiElementImages::new());
    }
    let resources = world.resources();
    let (Some(mut store), Some(mut sources), Some(mut images)) = (
        resources.borrow_mut::<UiDocumentStore>(),
        resources.borrow_mut::<UiDynamicImageSources>(),
        resources.borrow_mut::<UiElementImages>(),
    ) else {
        return Err(UiHandleRefusal::ForeignInstance.into());
    };
    let instance = store
        .get_mut(canvas)
        .ok_or(UiHandleRefusal::ForeignInstance)?;
    let node = instance.resolve(element)?;
    let key = element_key(canvas, element);
    let current = instance.nodes[node as usize].image_source.clone();
    let ours = images
        .shown
        .get(&key)
        .map(|shown| shown.source)
        .filter(|source| current == Some(acacia_ui_paint::UiImageSource::Dynamic(*source)));
    if ours.is_none()
        && let Some(stale) = images.shown.remove(&key)
    {
        // Whatever this element was handed before, it no longer shows it.
        sources.unregister(stale.source);
    }
    match (ours, image) {
        (Some(_), Some(image)) => {
            if let Some(shown) = images.shown.get_mut(&key) {
                shown.image = image;
            }
        }
        (Some(source), None) => {
            instance.set_dynamic_image_at(node, None);
            instance.nodes[node as usize].image_placement = None;
            sources.unregister(source);
            images.shown.remove(&key);
        }
        (None, Some(image)) => {
            if current.is_some() {
                return Err(UiElementImageRefusal::AlreadyAttached);
            }
            let source = UiDynamicSourceId::new(instance.target_window, element);
            instance.set_dynamic_image_at(node, Some(source));
            sources.register(source, UiDynamicSourceFormat::Texture);
            images.shown.insert(
                key,
                Shown {
                    source,
                    image,
                    exchange: None,
                    revision: 0,
                },
            );
        }
        (None, None) => {}
    }
    Ok(())
}

/// Before paint: let go of the elements that are gone and the images that
/// are, then copy what every remaining element shows.
///
/// An element is gone once its canvas unmounts or reloads, and its image once
/// the render texture is destroyed; that element goes back to drawing what its
/// document says. Something else replacing the element's image takes it over.
pub fn ui_element_image_system(world: &mut World) {
    let resources = world.resources();
    let Some(mut images) = resources.borrow_mut::<UiElementImages>() else {
        return;
    };
    if images.shown.is_empty() {
        return;
    }
    let (Some(mut store), Some(mut sources)) = (
        resources.borrow_mut::<UiDocumentStore>(),
        resources.borrow_mut::<UiDynamicImageSources>(),
    ) else {
        return;
    };
    let targets = resources.borrow::<RenderTextureRegistry>();
    images.shown.retain(|&(canvas, slot, generation), shown| {
        let element = UiElementId::new(slot, generation);
        let resolved = store
            .get_mut(canvas)
            .and_then(|instance| instance.resolve(element).ok().map(|node| (instance, node)));
        // An element that no longer draws this source was taken over, and
        // whoever took it over draws its own: only the source is let go.
        let keep = resolved.is_some_and(|(instance, node)| {
            if instance.dynamic_image_at(node) != Some(shown.source) {
                return false;
            }
            let UiElementImage::RenderTexture(bits) = shown.image;
            if targets
                .as_deref()
                .is_some_and(|targets| targets.get(Handle::from_bits(bits)).is_some())
            {
                return true;
            }
            instance.set_dynamic_image_at(node, None);
            instance.nodes[node as usize].image_placement = None;
            false
        });
        if !keep {
            sources.unregister(shown.source);
        }
        keep
    });
    let (Some(gpu), Some(targets), Some(textures)) = (
        resources.borrow::<GpuDevice>(),
        targets,
        resources.borrow::<TextureStore>(),
    ) else {
        return;
    };
    let UiElementImages { shown, revision } = &mut *images;
    for shown in shown.values_mut() {
        let UiElementImage::RenderTexture(bits) = shown.image;
        let Some(target) = targets.get(Handle::from_bits(bits)) else {
            continue;
        };
        // A render texture no camera has drawn into yet has no texture.
        let Some(texture) = target
            .color_texture
            .and_then(|color| textures.texture(color).ok())
        else {
            continue;
        };
        let (producer, _) = shown
            .exchange
            .get_or_insert_with(|| texture_exchange(&gpu, EXCHANGE));
        match copy(&gpu, producer, texture) {
            Ok(true) => {
                *revision += 1;
                shown.revision = *revision;
            }
            // Every spare slot is still shown or sampled: the copy waits for
            // the next frame.
            Ok(false) => {}
            Err(error) => tracing::error!(%error, "copying a UI element's render texture failed"),
        }
    }
}

/// Copy `texture` into a spare slot of `producer` and publish it, reporting
/// whether there was a slot to copy into.
fn copy(
    gpu: &GpuDevice,
    producer: &mut TextureProducer,
    texture: &Texture,
) -> Result<bool, acacia_gpu::GpuError> {
    let (width, height) = (texture.width(), texture.height());
    let Some(slot) = producer.acquire(width, height)? else {
        return Ok(false);
    };
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("ui element image copy"),
    });
    encoder.copy_texture_to_texture(
        whole(texture),
        whole(slot.texture()),
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish())?;
    producer.publish(slot);
    Ok(true)
}

fn whole(texture: &Texture) -> TexelCopyTextureInfo<'_> {
    TexelCopyTextureInfo {
        texture,
        mip_level: 0,
        origin: Origin3d::default(),
        aspect: TextureAspect::All,
    }
}

/// Offer paint the latest copy of every element's image. Paint binds a copy
/// again only when its revision is new.
pub fn ui_element_image_pump(world: &World, sink: &mut UiDynamicFrameSink<'_>) {
    let Some(images) = world.resources().borrow::<UiElementImages>() else {
        return;
    };
    for shown in images.shown.values() {
        let Some((_, consumer)) = &shown.exchange else {
            continue;
        };
        let Some(frame) = consumer.latest() else {
            continue;
        };
        let offered = UiDynamicFrame {
            width: frame.width,
            height: frame.height,
            revision: shown.revision,
            payload: UiDynamicFramePayload::Texture(UiDynamicTextureFrame {
                frame: &frame,
                consumer,
            }),
        };
        if let Err(error) = sink.submit(shown.source, offered) {
            tracing::error!(%error, "paint refused a UI element's render texture");
        }
    }
}

#[cfg(test)]
#[path = "tests/element_image/mod.rs"]
mod tests;
