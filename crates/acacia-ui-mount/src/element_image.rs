//! Images a script hands an element at run time.
//!
//! A render texture a camera draws into, or a runtime texture a script filled,
//! is shown where the element's image goes. The element presents it as a
//! dynamic image source, the way a package element presents its frames: the
//! document is not written, and the node draws whatever the source delivered
//! last.
//!
//! Paint never samples the texture itself. Once a frame, before paint, the
//! texture is copied into a small exchange and paint samples the latest copy.
//! A camera therefore draws into its target while paint samples the frame
//! before, a canvas can show the very texture it is drawn into, and a script
//! can change a runtime texture's pixels while it is shown.

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyTextureInfo, Texture};
use acacia_gpu::{
    GpuDevice, GpuTextureId, RenderTexture, RenderTextureRegistry, RuntimeTexture, RuntimeTextureRegistry,
    TextureConsumer, TextureExchangeDescriptor, TextureFormat as GpuTextureFormat, TextureProducer, TextureStore,
    texture_exchange,
};
use acacia_rhi::{Extent3d, Handle, Origin3d, TextureAspect, TextureFormat, TextureUsages};
use acacia_ui_api::UICommandError;
use acacia_ui_paint::{
    UIDynamicFrame, UIDynamicFramePayload, UIDynamicFrameSink, UIDynamicImageSources, UIDynamicSourceFormat,
    UIDynamicSourceId, UIDynamicTextureFrame,
};

use crate::mounted::{UIDocumentStore, UIHandleRefusal};

/// The format paint samples a copy in: the color format of a render texture
/// made with the default format, and of an Rgba8UnormSrgb runtime texture. A copy
/// keeps the format, and linear and sRGB twins do not copy into each other.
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
pub enum UIElementImage {
    /// A render texture, by the raw bits of its handle in the
    /// [`RenderTextureRegistry`].
    RenderTexture(u64),
    /// A runtime texture, by the raw bits of its handle in the
    /// [`RuntimeTextureRegistry`].
    Texture(u64),
}

/// Why an element was not handed an image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UIElementImageRefusal {
    /// The canvas has no mount, or the handle names no element of it.
    Handle(UIHandleRefusal),
    /// No render texture is registered under the handle.
    UnknownRenderTexture,
    /// No runtime texture is registered under the handle.
    UnknownTexture,
    /// The texture's format is one paint cannot show: only 8-bit sRGB with
    /// one sample is, which a render texture in the default format and an
    /// Rgba8UnormSrgb runtime texture are.
    UnsupportedFormat,
    /// The runtime texture has no GPU texture yet. Applying it once a GPU is
    /// present makes one.
    NotUploaded,
    /// The element already shows an image something else attached, such as
    /// the package that owns it.
    AlreadyAttached,
}

impl From<UIHandleRefusal> for UIElementImageRefusal {
    fn from(refusal: UIHandleRefusal) -> Self {
        Self::Handle(refusal)
    }
}

impl From<UIElementImageRefusal> for UICommandError {
    fn from(_: UIElementImageRefusal) -> Self {
        Self::UnknownElement
    }
}

impl std::fmt::Display for UIElementImageRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Handle(refusal) => write!(f, "the handle names no live element: {refusal:?}"),
            Self::UnknownRenderTexture => write!(f, "no render texture has this handle"),
            Self::UnknownTexture => write!(f, "no texture has this handle"),
            Self::UnsupportedFormat => write!(
                f,
                "only a render texture in the default format with one sample, or an Rgba8UnormSrgb \
                 texture, can be shown"
            ),
            Self::NotUploaded => write!(f, "the texture has no GPU texture yet; apply it once a GPU is present"),
            Self::AlreadyAttached => write!(f, "this element already shows an attached image"),
        }
    }
}

/// One element showing an image, and the exchange its copies go through.
struct Shown {
    source: UIDynamicSourceId,
    image: UIElementImage,
    exchange: Option<(TextureProducer, TextureConsumer)>,
    /// The revision of the copy published last, or zero before the first.
    revision: u64,
}

/// A canvas and one of its elements.
type ElementKey = (Entity, Entity);

/// The elements scripts handed an image, by canvas and element.
#[derive(Default)]
pub struct UIElementImages {
    shown: HashMap<ElementKey, Shown>,
    /// Every copy gets the next revision, so a source never offers paint an
    /// earlier revision than one it uploaded.
    revision: u64,
}

impl Resource for UIElementImages {}

impl UIElementImages {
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

    /// The canvas of every element that shows an image.
    pub fn canvases(&self) -> impl Iterator<Item = Entity> + '_ {
        self.shown.keys().map(|&(canvas, _)| canvas)
    }

    /// The image `element` of `canvas` was handed, while it still shows it.
    pub fn image(&self, canvas: Entity, element: Entity) -> Option<UIElementImage> {
        self.shown.get(&(canvas, element)).map(|shown| shown.image)
    }
}

/// Show `image` in `element` of `canvas`, or with `None` stop showing the one
/// it was handed.
///
/// The element draws the image where its image goes, scaled into its box the
/// way any image is. Handing it another image replaces the one it shows;
/// clearing an element that was handed nothing does nothing. An element whose
/// image something else attached refuses, and so does a texture paint cannot
/// show.
pub fn set_element_image(
    world: &mut World,
    canvas: Entity,
    element: Entity,
    image: Option<UIElementImage>,
) -> Result<(), UIElementImageRefusal> {
    if !world.resources().contains::<UIDynamicImageSources>() {
        world.insert_resource(UIDynamicImageSources::new());
    }
    let Some(mut store) = world.remove_resource::<UIDocumentStore>() else {
        return Err(UIHandleRefusal::ForeignInstance.into());
    };
    let mut sources = world.remove_resource::<UIDynamicImageSources>().unwrap_or_default();
    let result = set_element_image_with(world, &mut store, &mut sources, canvas, element, image);
    world.insert_resource(sources);
    world.insert_resource(store);
    result
}

/// [`set_element_image`] using store and source registries lent out by
/// [`crate::extension::ui_extension_system`].
pub(crate) fn set_element_image_with(
    world: &mut World,
    store: &mut UIDocumentStore,
    sources: &mut UIDynamicImageSources,
    canvas: Entity,
    element: Entity,
    image: Option<UIElementImage>,
) -> Result<(), UIElementImageRefusal> {
    if let Some(image) = image {
        check(world, image)?;
    }
    if !world.resources().contains::<UIElementImages>() {
        world.insert_resource(UIElementImages::new());
    }
    let mut images = world.remove_resource::<UIElementImages>().expect("inserted above");
    let result = set_element_image_inner(world, &mut images, store, sources, canvas, element, image);
    world.insert_resource(images);
    result
}

fn set_element_image_inner(
    world: &mut World,
    images: &mut UIElementImages,
    store: &mut UIDocumentStore,
    sources: &mut UIDynamicImageSources,
    canvas: Entity,
    element: Entity,
    image: Option<UIElementImage>,
) -> Result<(), UIElementImageRefusal> {
    let key = (canvas, element);
    let Some(instance) = store.get_mut(canvas) else {
        if image.is_none() {
            clear_unmounted_image(images.shown.remove(&key), sources);
            return Ok(());
        }
        return Err(UIHandleRefusal::ForeignInstance.into());
    };
    let node = match instance.resolve(world, element) {
        Ok(node) => node,
        Err(_) if image.is_none() => {
            clear_unmounted_image(images.shown.remove(&key), sources);
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    let current = world
        .get::<crate::components::UILayoutState>(node)
        .and_then(|l| l.image_source.clone());
    let ours = images
        .shown
        .get(&key)
        .map(|shown| shown.source)
        .filter(|source| current == Some(acacia_ui_paint::UIImageSource::Dynamic(*source)));
    if ours.is_none()
        && let Some(stale) = images.shown.remove(&key)
    {
        sources.unregister(stale.source);
    }
    match (ours, image) {
        (Some(_), Some(image)) => {
            if let Some(shown) = images.shown.get_mut(&key) {
                shown.image = image;
            }
        }
        (Some(source), None) => {
            instance.set_dynamic_image_slot(world, node, None);
            if let Some(mut layout) = world.get_component_mut::<crate::components::UILayoutState>(node) {
                layout.image_placement = None;
            }
            sources.unregister(source);
            images.shown.remove(&key);
        }
        (None, Some(image)) => {
            if current.is_some() {
                return Err(UIElementImageRefusal::AlreadyAttached);
            }
            let source = UIDynamicSourceId::new(instance.target_window, element);
            instance.set_dynamic_image_slot(world, node, Some(source));
            sources.register(source, UIDynamicSourceFormat::Texture);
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

/// Release a cleared entry's dynamic image source after its canvas or element
/// already departed the live document store.
fn clear_unmounted_image(shown: Option<Shown>, sources: &mut UIDynamicImageSources) {
    if let Some(stale) = shown {
        sources.unregister(stale.source);
    }
}

/// Refuse `image` unless it names a live texture paint can show.
fn check(world: &World, image: UIElementImage) -> Result<(), UIElementImageRefusal> {
    match image {
        UIElementImage::RenderTexture(bits) => {
            let targets = world.get_resource::<RenderTextureRegistry>();
            let target = targets
                .as_deref()
                .and_then(|targets| {
                    targets.get(Handle::<RenderTexture>::from_bits(bits).unwrap_or(Handle::PLACEHOLDER))
                })
                .ok_or(UIElementImageRefusal::UnknownRenderTexture)?;
            if acacia_gpu::engine::texture_format_to_rhi(target.format) != IMAGE_FORMAT
                || acacia_gpu::engine::RenderTextureState::of(target).sample_count != 1
            {
                return Err(UIElementImageRefusal::UnsupportedFormat);
            }
        }
        UIElementImage::Texture(bits) => {
            let textures = world.get_resource::<RuntimeTextureRegistry>();
            let texture = textures
                .as_deref()
                .and_then(|textures| {
                    textures.get(Handle::<RuntimeTexture>::from_bits(bits).unwrap_or(Handle::PLACEHOLDER))
                })
                .ok_or(UIElementImageRefusal::UnknownTexture)?;
            if texture.format != GpuTextureFormat::Rgba8UnormSrgb {
                return Err(UIElementImageRefusal::UnsupportedFormat);
            }
            if acacia_gpu::engine::RuntimeTextureState::of(texture)
                .gpu_texture
                .is_none()
            {
                return Err(UIElementImageRefusal::NotUploaded);
            }
        }
    }
    Ok(())
}

/// The registries an element's image lives in, either of them missing when
/// nothing registered one.
struct Registries<'a> {
    targets: Option<&'a RenderTextureRegistry>,
    textures: Option<&'a RuntimeTextureRegistry>,
}

impl Registries<'_> {
    /// Whether the texture `image` names is still registered.
    fn holds(&self, image: UIElementImage) -> bool {
        match image {
            UIElementImage::RenderTexture(bits) => self.targets.is_some_and(|targets| {
                targets
                    .get(Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER))
                    .is_some()
            }),
            UIElementImage::Texture(bits) => self.textures.is_some_and(|textures| {
                textures
                    .get(Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER))
                    .is_some()
            }),
        }
    }

    /// The GPU texture holding `image`'s pixels, once there is one: a render
    /// texture no camera has drawn into yet has none.
    fn gpu_texture(&self, image: UIElementImage) -> Option<GpuTextureId> {
        match image {
            UIElementImage::RenderTexture(bits) => {
                acacia_gpu::engine::RenderTextureState::of(
                    self.targets?
                        .get(Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER))?,
                )
                .color_texture
            }
            UIElementImage::Texture(bits) => {
                acacia_gpu::engine::RuntimeTextureState::of(
                    self.textures?
                        .get(Handle::from_bits(bits).unwrap_or(Handle::PLACEHOLDER))?,
                )
                .gpu_texture
            }
        }
    }
}

/// Before paint: let go of the elements that are gone and the images that
/// are, then copy what every remaining element shows.
///
/// An element is gone once its canvas unmounts or reloads, and its image once
/// its texture is destroyed; that element goes back to drawing what its
/// document says. Something else replacing the element's image takes it over.
pub fn ui_element_image_system(world: &mut World) {
    let Some(mut images) = world.remove_resource::<UIElementImages>() else {
        return;
    };
    if images.shown.is_empty() {
        world.insert_resource(images);
        return;
    }
    let Some(mut store) = world.remove_resource::<UIDocumentStore>() else {
        world.insert_resource(images);
        return;
    };
    let Some(mut sources) = world.remove_resource::<UIDynamicImageSources>() else {
        world.insert_resource(store);
        world.insert_resource(images);
        return;
    };
    let mut to_clear: Vec<(Entity, Entity)> = Vec::new();
    {
        let resources = world.resources();
        let targets = resources.borrow::<RenderTextureRegistry>();
        let textures = resources.borrow::<RuntimeTextureRegistry>();
        let registries = Registries {
            targets: targets.as_deref(),
            textures: textures.as_deref(),
        };
        images.shown.retain(|&(canvas, element), shown| {
            let resolved = store
                .get(canvas)
                .and_then(|instance| instance.resolve(world, element).ok().map(|node| (instance, node)));
            let keep = resolved.is_some_and(|(instance, node)| {
                if instance.dynamic_image_at(world, node) != Some(shown.source) {
                    return false;
                }
                if registries.holds(shown.image) {
                    return true;
                }
                to_clear.push((canvas, node));
                false
            });
            if !keep {
                sources.unregister(shown.source);
            }
            keep
        });
    }
    for (canvas, node) in to_clear {
        if let Some(instance) = store.get_mut(canvas) {
            instance.set_dynamic_image_slot(world, node, None);
            if let Some(mut layout) = world.get_component_mut::<crate::components::UILayoutState>(node) {
                layout.image_placement = None;
            }
        }
    }
    {
        let resources = world.resources();
        let targets = resources.borrow::<RenderTextureRegistry>();
        let textures = resources.borrow::<RuntimeTextureRegistry>();
        let registries = Registries {
            targets: targets.as_deref(),
            textures: textures.as_deref(),
        };
        if let (Some(gpu), Some(gpu_textures)) = (resources.borrow::<GpuDevice>(), resources.borrow::<TextureStore>()) {
            let UIElementImages { shown, revision } = &mut images;
            for shown in shown.values_mut() {
                let Some(texture) = registries
                    .gpu_texture(shown.image)
                    .and_then(|handle| gpu_textures.texture(handle).ok())
                else {
                    continue;
                };
                let (producer, _) = shown.exchange.get_or_insert_with(|| texture_exchange(&gpu, EXCHANGE));
                match copy(&gpu, producer, texture) {
                    Ok(true) => {
                        *revision += 1;
                        shown.revision = *revision;
                    }
                    Ok(false) => {}
                    Err(error) => tracing::error!(%error, "copying a UI element's image failed"),
                }
            }
        }
    }
    world.insert_resource(sources);
    world.insert_resource(store);
    world.insert_resource(images);
}

/// Copy `texture` into a spare slot of `producer` and publish it, reporting
/// whether there was a slot to copy into.
fn copy(gpu: &GpuDevice, producer: &mut TextureProducer, texture: &Texture) -> Result<bool, acacia_gpu::GpuError> {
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
pub fn ui_element_image_pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
    let Some(images) = world.resources().borrow::<UIElementImages>() else {
        return;
    };
    for shown in images.shown.values() {
        let Some((_, consumer)) = &shown.exchange else {
            continue;
        };
        let Some(frame) = consumer.latest() else {
            continue;
        };
        let offered = UIDynamicFrame {
            width: frame.width,
            height: frame.height,
            revision: shown.revision,
            payload: UIDynamicFramePayload::Texture(UIDynamicTextureFrame {
                frame: &frame,
                consumer,
            }),
        };
        if let Err(error) = sink.submit(shown.source, offered) {
            tracing::error!(%error, "paint refused a UI element's image");
        }
    }
}

#[cfg(test)]
#[path = "tests/element_image/mod.rs"]
mod tests;
