//! Images a script hands an element at run time.
//!
//! A [`UIImage`] is shown where the element's image goes. A sprite or an
//! imported texture asset is a catalog image: the element draws it by asset
//! id, through the resolvers markup images go through. A runtime texture, a
//! render texture, or the render texture a render texture asset draws into
//! is presented as a dynamic image source, the way a package element presents
//! its frames: the document is not written, and the node draws whatever the
//! source delivered last.
//!
//! Paint never samples such a texture itself. Once a frame, before paint, the
//! texture is resolved and copied into a small exchange, and paint samples the
//! latest copy. A camera therefore draws into its target while paint samples
//! the frame before, a canvas can show the very texture it is drawn into, and
//! a script can change a runtime texture's pixels while it is shown.
//!
//! Handing an element an image refuses only an element that is not there and
//! one whose image something else attached. A texture that is missing, not
//! loaded or in a format paint cannot show draws nothing, and is reported once
//! for that element and that image. Neither the image it replaced nor what it
//! held before it stopped resolving stays on the element: the element's source
//! is registered with paint only while its image has a copy, and paint drops
//! the texture of a source that is not.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_app::FrameDemand;
use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{AssetId, AssetRef, AssetState, Entity, TextureColorSpace, TextureRef};
use acacia_ecs::{Resource, World};
use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyTextureInfo, Texture as GpuTexture};
use acacia_gpu::{
    GpuDevice, RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, RuntimeTextureEntry, RuntimeTextureRegistry,
    TextureConsumer, TextureExchangeDescriptor, TextureProducer, TextureStore, texture_exchange,
};
use acacia_image::Texture;
use acacia_render::render_texture_asset::RenderTexture;
use acacia_render::{TextureResolveError, resolve_sampled};
use acacia_rhi::{Extent3d, Handle, Origin3d, TextureAspect, TextureFormat, TextureUsages};
use acacia_ui_api::UICommandError;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{
    UIDynamicFrame, UIDynamicFramePayload, UIDynamicFrameSink, UIDynamicImageSources, UIDynamicSourceFormat,
    UIDynamicSourceId, UIDynamicTextureFrame, UIImageSource,
};

use crate::components::UILayoutState;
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

/// What a UI element shows in place of its content: a whole texture or, with
/// the 2D renderer built, a sprite's rect of its atlas. [`UIImage::nil`] shows
/// nothing, and the element draws its content.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UIImage {
    /// A whole texture.
    Texture(TextureRef),
    /// A sprite asset's rect of its atlas.
    #[cfg(feature = "rendering2d")]
    Sprite(AssetRef<acacia_render2d::Sprite>),
}

impl UIImage {
    /// The image that shows nothing.
    pub const fn nil() -> Self {
        Self::Texture(TextureRef::nil())
    }

    /// Whether this image shows nothing: a nil texture or a nil sprite.
    pub fn is_nil(&self) -> bool {
        match self {
            Self::Texture(texture) => texture.is_nil(),
            #[cfg(feature = "rendering2d")]
            Self::Sprite(sprite) => sprite.is_nil(),
        }
    }

    /// The whole texture this image shows, or `None` for a sprite.
    pub(crate) fn texture(self) -> Option<TextureRef> {
        match self {
            Self::Texture(texture) => Some(texture),
            #[cfg(feature = "rendering2d")]
            Self::Sprite(_) => None,
        }
    }

    /// The asset id a catalog image draws by, or `None` for a texture the
    /// element copies.
    fn catalog_id(self) -> Option<AssetId> {
        match self {
            Self::Texture(texture) => match texture_ref_parts(texture) {
                TextureRefParts::Texture(id) => Some(id),
                _ => None,
            },
            #[cfg(feature = "rendering2d")]
            Self::Sprite(sprite) => Some(sprite.id()),
        }
    }
}

impl Default for UIImage {
    fn default() -> Self {
        Self::nil()
    }
}

impl From<TextureRef> for UIImage {
    fn from(texture: TextureRef) -> Self {
        Self::Texture(texture)
    }
}

impl From<AssetRef<Texture>> for UIImage {
    fn from(texture: AssetRef<Texture>) -> Self {
        Self::Texture(texture.into())
    }
}

impl From<AssetRef<RenderTexture>> for UIImage {
    fn from(texture: AssetRef<RenderTexture>) -> Self {
        Self::Texture(texture.into())
    }
}

/// A nil sprite gives [`UIImage::nil`].
#[cfg(feature = "rendering2d")]
impl From<AssetRef<acacia_render2d::Sprite>> for UIImage {
    fn from(sprite: AssetRef<acacia_render2d::Sprite>) -> Self {
        if sprite.is_nil() {
            Self::nil()
        } else {
            Self::Sprite(sprite)
        }
    }
}

/// What a [`UIImage`] holds, spelled the same whichever packages are built,
/// for the engine code that carries an image across the C ABI or a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UIImageParts {
    /// A whole texture.
    Texture(TextureRef),
    /// A sprite asset, by id.
    Sprite(AssetId),
}

/// What `image` holds.
pub fn ui_image_parts(image: UIImage) -> UIImageParts {
    match image {
        UIImage::Texture(texture) => UIImageParts::Texture(texture),
        #[cfg(feature = "rendering2d")]
        UIImage::Sprite(sprite) => UIImageParts::Sprite(sprite.id()),
    }
}

/// The image `parts` spell, or `None` for a sprite where the 2D rendering
/// package is not built. A nil sprite id gives [`UIImage::nil`].
pub fn ui_image_from_parts(parts: UIImageParts) -> Option<UIImage> {
    match parts {
        UIImageParts::Texture(texture) => Some(UIImage::Texture(texture)),
        #[cfg(feature = "rendering2d")]
        UIImageParts::Sprite(id) => Some(AssetRef::<acacia_render2d::Sprite>::new(id).into()),
        #[cfg(not(feature = "rendering2d"))]
        UIImageParts::Sprite(_) => None,
    }
}

/// Why an element was not handed an image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UIElementImageRefusal {
    /// The canvas has no mount, or the handle names no element of it.
    Handle(UIHandleRefusal),
    /// The element already shows an image something else attached, such as
    /// the package that owns it.
    AlreadyAttached,
    /// The RGBA8 image has zero dimensions or a byte length that disagrees with
    /// its dimensions.
    InvalidRgba8,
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
            Self::AlreadyAttached => write!(f, "this element already shows an attached image"),
            Self::InvalidRgba8 => write!(f, "the RGBA8 image dimensions or pixel byte count are invalid"),
        }
    }
}

/// How an element draws the image it was handed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drawn {
    /// A catalog image, by asset id.
    Catalog(AssetId),
    /// A texture copied into an exchange once a frame.
    Copied(UIDynamicSourceId),
    /// CPU-owned sRGB straight-alpha RGBA8 pixels uploaded on change.
    Rgba8(UIDynamicSourceId),
}

impl Drawn {
    /// The source the element's image slot holds while it draws this.
    fn source(self) -> UIImageSource {
        match self {
            Self::Catalog(id) => UIImageSource::Id(id),
            Self::Copied(source) | Self::Rgba8(source) => UIImageSource::Dynamic(source),
        }
    }

    fn release(self, sources: &mut UIDynamicImageSources) {
        match self {
            Self::Copied(source) | Self::Rgba8(source) => {
                sources.unregister(source);
            }
            Self::Catalog(_) => {}
        }
    }
}

/// CPU-owned tightly packed top-down RGBA8 sRGB straight-alpha image pixels.
#[derive(Clone)]
struct Rgba8Data {
    width: u32,
    height: u32,
    pixels: Arc<[u8]>,
}

impl Rgba8Data {
    fn matches(&self, width: u32, height: u32, pixels: &Arc<[u8]>) -> bool {
        self.width == width
            && self.height == height
            && (Arc::ptr_eq(&self.pixels, pixels) || self.pixels.as_ref() == pixels.as_ref())
    }
}

/// One element showing an image, and the exchange or pixels it draws from.
struct Shown {
    image: UIImage,
    rgba8: Option<Rgba8Data>,
    drawn: Drawn,
    /// Reused across copied images on this element while spare slots exist, so
    /// changing a copied image every frame does not allocate fresh exchange
    /// textures; replaced only when every slot is still lent and a new image
    /// needs its first copy.
    exchange: Option<(TextureProducer, TextureConsumer)>,
    /// The revision of the image's copy or RGBA8 pixels published last, or zero
    /// while a copied texture has none and the element draws nothing.
    revision: u64,
    /// Whether the image failing to resolve was reported already.
    reported: bool,
}

impl Shown {
    /// Let go of every copy of the image.
    fn drop_copies(&mut self) {
        self.exchange = None;
        self.revision = 0;
    }

    /// Register `source` with paint while the image has a copy to draw.
    fn offer(&self, source: UIDynamicSourceId, sources: &mut UIDynamicImageSources) {
        if self.revision == 0 {
            sources.unregister(source);
        } else {
            sources.register(source, UIDynamicSourceFormat::Texture);
        }
    }

    /// Report why the image draws nothing, once for this element and image.
    fn report(&mut self, reason: &dyn std::fmt::Display) {
        if !std::mem::replace(&mut self.reported, true) {
            tracing::warn!(%reason, image = ?self.image, "a UI element draws nothing for its image");
        }
    }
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

    /// The canvas of every element that copies its image from a runtime or
    /// render texture, whose pixels change without marking the element. A
    /// catalog image marks it when it is set or taken back, and the asset
    /// server asks for a frame when it loads.
    pub fn canvases(&self) -> impl Iterator<Item = Entity> + '_ {
        self.shown
            .iter()
            .filter(|(_, shown)| matches!(shown.drawn, Drawn::Copied(_)))
            .map(|(&(canvas, _), _)| canvas)
    }

    /// The image `element` of `canvas` was handed, while it still shows it.
    pub fn image(&self, canvas: Entity, element: Entity) -> Option<UIImage> {
        self.shown
            .get(&(canvas, element))
            .filter(|shown| shown.rgba8.is_none())
            .map(|shown| shown.image)
    }

    /// The RGBA8 image `(width, height, pixels, revision)` `element` of
    /// `canvas` was handed, while it still shows it.
    pub fn rgba8(&self, canvas: Entity, element: Entity) -> Option<(u32, u32, &[u8], u64)> {
        self.shown.get(&(canvas, element)).and_then(|shown| {
            shown
                .rgba8
                .as_ref()
                .map(|rgba8| (rgba8.width, rgba8.height, rgba8.pixels.as_ref(), shown.revision))
        })
    }
}

/// The image a script handed `element` of `canvas`, while the element still
/// draws it, or [`UIImage::nil`].
pub fn element_image(world: &World, canvas: Entity, element: Entity) -> UIImage {
    let shown = world.get_resource::<UIElementImages>().and_then(|images| {
        images
            .shown
            .get(&(canvas, element))
            .filter(|shown| shown.rgba8.is_none())
            .map(|shown| (shown.image, shown.drawn))
    });
    let Some((image, drawn)) = shown else {
        return UIImage::nil();
    };
    let node = world
        .get_resource::<UIDocumentStore>()
        .and_then(|store| store.get(canvas)?.resolve(world, element).ok());
    let draws = node.is_some_and(|node| {
        world
            .get::<UILayoutState>(node)
            .is_some_and(|layout| layout.image_source == Some(drawn.source()))
    });
    if draws { image } else { UIImage::nil() }
}

/// Show `image` in `element` of `canvas`, or with [`UIImage::nil`] stop
/// showing the one it was handed.
///
/// The element draws the image where its image goes, scaled into its box the
/// way any image is. Handing it another image replaces the one it shows;
/// clearing an element that was handed nothing does nothing. An element whose
/// image something else attached refuses.
pub fn set_element_image(
    world: &mut World,
    canvas: Entity,
    element: Entity,
    image: UIImage,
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
    image: UIImage,
) -> Result<(), UIElementImageRefusal> {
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
    image: UIImage,
) -> Result<(), UIElementImageRefusal> {
    let key = (canvas, element);
    let clearing = image.is_nil();
    let Some(instance) = store.get_mut(canvas) else {
        if clearing {
            release_departed(images.shown.remove(&key), sources);
            return Ok(());
        }
        return Err(UIHandleRefusal::ForeignInstance.into());
    };
    let node = match instance.resolve(world, element) {
        Ok(node) => node,
        Err(_) if clearing => {
            release_departed(images.shown.remove(&key), sources);
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    let current = world.get::<UILayoutState>(node).and_then(|l| l.image_source.clone());
    let ours = images
        .shown
        .get(&key)
        .map(|shown| shown.drawn)
        .filter(|drawn| current == Some(drawn.source()));
    if ours.is_none()
        && let Some(stale) = images.shown.remove(&key)
    {
        stale.drawn.release(sources);
    }
    if clearing {
        if let Some(drawn) = ours {
            instance.set_image_source_slot(world, node, None);
            if let Some(mut layout) = world.get_component_mut::<UILayoutState>(node) {
                layout.image_placement = None;
            }
            drawn.release(sources);
            images.shown.remove(&key);
        }
        return Ok(());
    }
    if ours.is_none() && current.is_some() {
        return Err(UIElementImageRefusal::AlreadyAttached);
    }
    let drawn = match (image.catalog_id(), ours) {
        (Some(id), _) => Drawn::Catalog(id),
        (None, Some(copied @ Drawn::Copied(_))) => copied,
        (None, _) => {
            let source = UIDynamicSourceId::new(instance.target_window, element);
            sources.register(source, UIDynamicSourceFormat::Texture);
            Drawn::Copied(source)
        }
    };
    instance.set_image_source_slot(world, node, Some(drawn.source()));
    let shown = images.shown.entry(key).or_insert(Shown {
        image,
        rgba8: None,
        drawn,
        exchange: None,
        revision: 0,
        reported: false,
    });
    let previous_drawn = shown.drawn;
    if shown.drawn != drawn {
        if matches!(drawn, Drawn::Catalog(_)) {
            shown.drawn.release(sources);
        }
        shown.drawn = drawn;
    }
    let switched_from_rgba8 = shown.rgba8.take().is_some();
    if switched_from_rgba8 || shown.image != image {
        shown.image = image;
        if !switched_from_rgba8 && retains_exchange(previous_drawn, drawn) {
            // Keep the exchange so its spare slots absorb the new image
            // without allocating new textures; clear the revision so an
            // undrawable replacement never falls back to the previous frame.
            shown.revision = 0;
        } else {
            shown.drop_copies();
        }
        shown.reported = false;
        instance.mark_dirty_slot(world, node, DirtyFlags::PAINT_DIRTY);
        if let Some(demand) = world.get_resource::<FrameDemand>() {
            demand.request_frame();
        }
    }
    Ok(())
}

/// Whether replacing an element's drawn source keeps its copied-texture
/// exchange for slot reuse.
fn retains_exchange(previous: Drawn, next: Drawn) -> bool {
    matches!((previous, next), (Drawn::Copied(_), Drawn::Copied(_)))
}

/// Show CPU-owned RGBA8 sRGB straight-alpha pixels (rows top-to-bottom, no
/// padding) in `element` of `canvas`.
///
/// Shares ownership with [`set_element_image`] so whichever call ran last wins.
/// Setting equal pixels on a subsequent pass leaves the upload revision
/// unchanged so paint does not re-upload them.
pub fn set_element_rgba8_image(
    world: &mut World,
    canvas: Entity,
    element: Entity,
    width: u32,
    height: u32,
    pixels: Arc<[u8]>,
) -> Result<(), UIElementImageRefusal> {
    let expected = usize::try_from(u64::from(width) * u64::from(height) * 4).ok();
    if width == 0 || height == 0 || expected != Some(pixels.len()) {
        return Err(UIElementImageRefusal::InvalidRgba8);
    }
    if !world.resources().contains::<UIDynamicImageSources>() {
        world.insert_resource(UIDynamicImageSources::new());
    }
    let Some(mut store) = world.remove_resource::<UIDocumentStore>() else {
        return Err(UIHandleRefusal::ForeignInstance.into());
    };
    let mut sources = world.remove_resource::<UIDynamicImageSources>().unwrap_or_default();
    if !world.resources().contains::<UIElementImages>() {
        world.insert_resource(UIElementImages::new());
    }
    let mut images = world.remove_resource::<UIElementImages>().expect("inserted above");
    let result = set_element_rgba8_image_inner(
        world,
        &mut images,
        &mut store,
        &mut sources,
        canvas,
        element,
        width,
        height,
        pixels,
    );
    world.insert_resource(images);
    world.insert_resource(sources);
    world.insert_resource(store);
    result
}

#[allow(clippy::too_many_arguments)]
fn set_element_rgba8_image_inner(
    world: &mut World,
    images: &mut UIElementImages,
    store: &mut UIDocumentStore,
    sources: &mut UIDynamicImageSources,
    canvas: Entity,
    element: Entity,
    width: u32,
    height: u32,
    pixels: Arc<[u8]>,
) -> Result<(), UIElementImageRefusal> {
    let key = (canvas, element);
    let Some(instance) = store.get_mut(canvas) else {
        return Err(UIHandleRefusal::ForeignInstance.into());
    };
    let node = instance.resolve(world, element)?;
    let current = world.get::<UILayoutState>(node).and_then(|l| l.image_source.clone());
    let ours = images
        .shown
        .get(&key)
        .map(|shown| shown.drawn)
        .filter(|drawn| current == Some(drawn.source()));
    if ours.is_none()
        && let Some(stale) = images.shown.remove(&key)
    {
        stale.drawn.release(sources);
    }
    if ours.is_none() && current.is_some() {
        return Err(UIElementImageRefusal::AlreadyAttached);
    }
    let source = UIDynamicSourceId::new(instance.target_window, element);
    if matches!(ours, Some(Drawn::Rgba8(existing)) if existing == source)
        && let Some(shown) = images.shown.get(&key)
        && shown
            .rgba8
            .as_ref()
            .is_some_and(|existing| existing.matches(width, height, &pixels))
    {
        return Ok(());
    }
    sources.register(source, UIDynamicSourceFormat::Rgba8);
    let drawn = Drawn::Rgba8(source);
    instance.set_image_source_slot(world, node, Some(drawn.source()));
    instance.mark_dirty_slot(world, node, DirtyFlags::PAINT_DIRTY);
    if let Some(demand) = world.get_resource::<FrameDemand>() {
        demand.request_frame();
    }
    images.revision += 1;
    let revision = images.revision;
    images.shown.insert(
        key,
        Shown {
            image: UIImage::nil(),
            rgba8: Some(Rgba8Data { width, height, pixels }),
            drawn,
            exchange: None,
            revision,
            reported: false,
        },
    );
    Ok(())
}

/// Release a cleared entry's dynamic image source after its canvas or element
/// already departed the live document store.
fn release_departed(shown: Option<Shown>, sources: &mut UIDynamicImageSources) {
    if let Some(stale) = shown {
        stale.drawn.release(sources);
    }
}

/// Whether the runtime or render texture `image` names is still registered.
/// Every other image is live: an asset may load later.
fn is_live(
    image: UIImage,
    targets: Option<&RuntimeRenderTextureRegistry>,
    textures: Option<&RuntimeTextureRegistry>,
) -> bool {
    let Some(texture) = image.texture() else {
        return true;
    };
    match texture_ref_parts(texture) {
        TextureRefParts::RuntimeTexture(bits) => textures.is_some_and(|textures| {
            textures
                .get(Handle::<RuntimeTextureEntry>::from_bits(bits).unwrap_or(Handle::PLACEHOLDER))
                .is_some()
        }),
        TextureRefParts::RuntimeRenderTexture(bits) => targets.is_some_and(|targets| {
            targets
                .get(Handle::<RuntimeRenderTextureEntry>::from_bits(bits).unwrap_or(Handle::PLACEHOLDER))
                .is_some()
        }),
        _ => true,
    }
}

/// The texture an element copies `image` from, or `None` for a catalog image.
fn copied_texture(image: UIImage) -> Option<TextureRef> {
    image.texture().filter(|_| image.catalog_id().is_none())
}

/// Before paint: let go of the elements that are gone and the images that
/// are, then copy what every remaining element copies.
///
/// An element is gone once its canvas unmounts or reloads, and a runtime or
/// render texture once it is destroyed; that element goes back to drawing what
/// its document says. Something else replacing the element's image takes it
/// over.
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
        let targets = resources.borrow::<RuntimeRenderTextureRegistry>();
        let textures = resources.borrow::<RuntimeTextureRegistry>();
        images.shown.retain(|&(canvas, element), shown| {
            let resolved = store
                .get(canvas)
                .and_then(|instance| instance.resolve(world, element).ok());
            let keep = resolved.is_some_and(|node| {
                let draws = world
                    .get::<UILayoutState>(node)
                    .is_some_and(|layout| layout.image_source == Some(shown.drawn.source()));
                if !draws {
                    return false;
                }
                if is_live(shown.image, targets.as_deref(), textures.as_deref()) {
                    return true;
                }
                to_clear.push((canvas, node));
                false
            });
            if !keep {
                shown.drawn.release(&mut sources);
            }
            keep
        });
    }
    for (canvas, node) in to_clear {
        if let Some(instance) = store.get_mut(canvas) {
            instance.set_image_source_slot(world, node, None);
            if let Some(mut layout) = world.get_component_mut::<UILayoutState>(node) {
                layout.image_placement = None;
            }
        }
    }
    copy_images(world, &mut images, &mut sources);
    world.insert_resource(sources);
    world.insert_resource(store);
    world.insert_resource(images);
}

/// Copy the image of every element that copies one, once a GPU is present, and
/// offer paint the elements that have a copy to draw.
fn copy_images(world: &mut World, images: &mut UIElementImages, sources: &mut UIDynamicImageSources) {
    if !world.resources().contains::<GpuDevice>() || !world.resources().contains::<TextureStore>() {
        return;
    }
    let UIElementImages { shown, revision } = images;
    for shown in shown.values_mut() {
        let (Drawn::Copied(source), Some(texture)) = (shown.drawn, copied_texture(shown.image)) else {
            continue;
        };
        match copy_image(world, shown, texture) {
            Ok(true) => {
                *revision += 1;
                shown.revision = *revision;
            }
            Ok(false) => {}
            Err(undrawable) => {
                shown.drop_copies();
                if let Some(reason) = undrawable {
                    shown.report(&reason);
                }
            }
        }
        shown.offer(source, sources);
    }
}

/// Copy `texture`, the image of `shown`, into its exchange, reporting whether
/// there is a new copy. An image that cannot be drawn is an error, with the
/// reason to report unless it is only loading.
fn copy_image(world: &mut World, shown: &mut Shown, texture: TextureRef) -> Result<bool, Option<String>> {
    let texture = resolve_sampled(world, texture, TextureColorSpace::Srgb).map_err(|error| match error {
        TextureResolveError::AssetNotLoaded {
            state: AssetState::NotLoaded | AssetState::Loading,
            ..
        } => None,
        error => Some(error.to_string()),
    })?;
    let (gpu, textures) = (world.resource::<GpuDevice>(), world.resource::<TextureStore>());
    let texture = textures.texture(texture).map_err(|error| Some(error.to_string()))?;
    if texture.format() != IMAGE_FORMAT || texture.sample_count() != 1 {
        return Err(Some(
            "only an Rgba8UnormSrgb texture with one sample can be shown".to_owned(),
        ));
    }
    let (producer, _) = shown.exchange.get_or_insert_with(|| texture_exchange(&gpu, EXCHANGE));
    match copy(&gpu, producer, texture) {
        Ok(true) => Ok(true),
        Ok(false) if shown.revision == 0 => {
            // Every slot of the retained exchange is still lent to paint while
            // a newly switched image needs its first copy; start a fresh
            // exchange so the replacement draws in this frame without a gap.
            let (producer, _) = shown.exchange.insert(texture_exchange(&gpu, EXCHANGE));
            Ok(copy(&gpu, producer, texture).unwrap_or_else(|error| {
                tracing::error!(%error, "copying a UI element's image failed");
                false
            }))
        }
        Ok(false) => Ok(false),
        Err(error) => {
            tracing::error!(%error, "copying a UI element's image failed");
            Ok(false)
        }
    }
}

/// Copy `texture` into a spare slot of `producer` and publish it, reporting
/// whether there was a slot to copy into.
fn copy(gpu: &GpuDevice, producer: &mut TextureProducer, texture: &GpuTexture) -> Result<bool, acacia_gpu::GpuError> {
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

fn whole(texture: &GpuTexture) -> TexelCopyTextureInfo<'_> {
    TexelCopyTextureInfo {
        texture,
        mip_level: 0,
        origin: Origin3d::default(),
        aspect: TextureAspect::All,
    }
}

/// Offer paint the latest copy or RGBA8 pixels of every element's image. Paint
/// binds or uploads again only when its revision is new.
pub fn ui_element_image_pump(world: &World, sink: &mut UIDynamicFrameSink<'_>) {
    let Some(images) = world.resources().borrow::<UIElementImages>() else {
        return;
    };
    for shown in images.shown.values() {
        match (shown.drawn, &shown.rgba8, &shown.exchange) {
            (Drawn::Rgba8(source), Some(rgba8), _) => {
                if sink.uploaded_revision(source) == Some(shown.revision) {
                    continue;
                }
                let offered = UIDynamicFrame {
                    width: rgba8.width,
                    height: rgba8.height,
                    revision: shown.revision,
                    payload: UIDynamicFramePayload::Rgba8(&rgba8.pixels),
                };
                if let Err(error) = sink.submit(source, offered) {
                    tracing::error!(%error, "paint refused a UI element's RGBA8 image");
                }
            }
            (Drawn::Copied(source), _, Some((_, consumer))) if shown.revision > 0 => {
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
                if let Err(error) = sink.submit(source, offered) {
                    tracing::error!(%error, "paint refused a UI element's image");
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "tests/element_image/mod.rs"]
mod tests;
