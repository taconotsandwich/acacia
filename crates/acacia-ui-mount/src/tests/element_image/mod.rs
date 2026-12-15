//! A script hands an element a render texture or a runtime texture to show,
//! and takes it back.
//!
//! Nothing here draws: what is pinned is which source the element draws, the
//! refusals, and that a source never outlives the element, the canvas or the
//! texture it belongs to.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_gpu::{
    GpuTextureId, RenderTextureFormat, RenderTextureRegistry, RuntimeTextureFormat, RuntimeTextureRegistry,
    TextureStore,
};
use acacia_rhi::Handle;
use acacia_ui_core::{CompiledUIDocument, DomTree};
use acacia_ui_paint::{UIDynamicImageSources, UIDynamicSourceId, UIImageSource};

use super::{UIElementImage, UIElementImageRefusal, UIElementImages, set_element_image, ui_element_image_system};
use crate::UiElementId;
use crate::mounted::{MountedUIInstance, UIDocumentStore, UIHandleRefusal};

/// The node of the one element the document holds.
const IMAGE: u32 = 2;

/// A body holding one image element.
fn built() -> Arc<CompiledUIDocument> {
    let mut dom = DomTree::new();
    let root = dom.root;
    let body = dom.add_node(root, "body");
    dom.add_node(body, "img");
    Arc::new(crate::test_support::from_dom(dom, Vec::new()))
}

/// One mounted canvas, empty render texture and runtime texture registries,
/// and no GPU.
struct Harness {
    world: World,
    canvas: Entity,
    element: UiElementId,
}

impl Harness {
    fn new() -> Self {
        let mut world = World::new();
        let canvas = world.spawn();
        let instance = MountedUIInstance::new(built(), None);
        let element = instance.identify(IMAGE);
        let mut store = UIDocumentStore::new();
        store.insert(canvas, instance);
        world.insert_resource(store);
        world.insert_resource(RenderTextureRegistry::new());
        world.insert_resource(RuntimeTextureRegistry::new());
        Self { world, canvas, element }
    }

    fn target(&mut self, format: RenderTextureFormat) -> u64 {
        self.world
            .resource_mut::<RenderTextureRegistry>()
            .create(4, 2, format)
            .expect("a render texture with area is created")
            .value()
    }

    fn destroy(&mut self, bits: u64) {
        assert!(
            self.world
                .resource_mut::<RenderTextureRegistry>()
                .destroy(acacia_rhi::Handle::from_bits(bits).unwrap())
        );
    }

    /// A 4x2 runtime texture of `format`, backed by a stand-in GPU texture
    /// when `uploaded`: nothing here draws, so none has to exist.
    fn texture(&mut self, format: RuntimeTextureFormat, uploaded: bool) -> u64 {
        let registry = self.world.resource_mut::<RuntimeTextureRegistry>();
        let handle = registry.create(4, 2, format).expect("a texture with area is created");
        if uploaded {
            registry
                .get_mut(handle)
                .expect("the texture was just created")
                .gpu_texture = Some(GpuTextureId::from_parts(7, 1).unwrap());
        }
        handle.value()
    }

    fn destroy_texture(&mut self, bits: u64) {
        assert!(
            self.world
                .resource_mut::<RuntimeTextureRegistry>()
                .destroy_with_gpu_texture(Handle::from_bits(bits).unwrap(), &mut TextureStore::new())
        );
    }

    fn set(&mut self, image: Option<UIElementImage>) -> Result<(), UIElementImageRefusal> {
        set_element_image(&mut self.world, self.canvas, self.element, image)
    }

    fn show(&mut self, bits: u64) -> Result<(), UIElementImageRefusal> {
        self.set(Some(UIElementImage::RenderTexture(bits)))
    }

    /// What the element draws in place of its content.
    fn drawn(&self) -> Option<UIImageSource> {
        let store = self.world.resource::<UIDocumentStore>();
        let instance = store.get(self.canvas)?;
        let node = instance.resolve(self.element).ok()?;
        instance.view().live_node(node)?.state().image_source.clone()
    }

    fn source(&self) -> UIDynamicSourceId {
        let store = self.world.resource::<UIDocumentStore>();
        let instance = store.get(self.canvas).expect("the canvas is mounted");
        UIDynamicSourceId::new(instance.target_window, self.element)
    }

    fn sources(&self) -> usize {
        self.world
            .get_resource::<UIDynamicImageSources>()
            .map_or(0, |sources| sources.len())
    }

    fn shown(&self) -> Option<UIElementImage> {
        self.world
            .get_resource::<UIElementImages>()
            .and_then(|images| images.image(self.canvas, self.element))
    }
}

#[test]
fn an_element_shows_a_render_texture_until_it_is_cleared() {
    let mut harness = Harness::new();
    let target = harness.target(RenderTextureFormat::Default);

    assert_eq!(harness.show(target), Ok(()));
    let source = harness.source();
    assert_eq!(harness.drawn(), Some(UIImageSource::Dynamic(source)));
    assert_eq!(harness.sources(), 1);
    assert_eq!(harness.shown(), Some(UIElementImage::RenderTexture(target)));

    assert_eq!(harness.set(None), Ok(()));
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);

    // Clearing an element that shows nothing is not a refusal.
    assert_eq!(harness.set(None), Ok(()));
    assert_eq!(harness.drawn(), None);
}

#[test]
fn another_render_texture_replaces_the_one_shown_through_the_same_source() {
    let mut harness = Harness::new();
    let first = harness.target(RenderTextureFormat::Default);
    let second = harness.target(RenderTextureFormat::Default);

    assert_eq!(harness.show(first), Ok(()));
    let drawn = harness.drawn();
    assert_eq!(harness.show(second), Ok(()));

    assert_eq!(harness.drawn(), drawn);
    assert_eq!(harness.sources(), 1);
    assert_eq!(harness.shown(), Some(UIElementImage::RenderTexture(second)));
}

#[test]
fn refusals_leave_the_element_as_it_was() {
    let mut harness = Harness::new();
    let destroyed = harness.target(RenderTextureFormat::Default);
    harness.destroy(destroyed);
    assert_eq!(
        harness.show(destroyed),
        Err(UIElementImageRefusal::UnknownRenderTexture)
    );
    let hdr = harness.target(RenderTextureFormat::RGBA16Float);
    assert_eq!(harness.show(hdr), Err(UIElementImageRefusal::UnsupportedFormat));
    assert_eq!(harness.drawn(), None);

    let target = harness.target(RenderTextureFormat::Default);
    let stale = UiElementId::new(harness.element.slot, harness.element.generation + 1);
    assert_eq!(
        set_element_image(
            &mut harness.world,
            harness.canvas,
            stale,
            Some(UIElementImage::RenderTexture(target)),
        ),
        Err(UIElementImageRefusal::Handle(UIHandleRefusal::Stale))
    );
    let unmounted = harness.world.spawn();
    assert_eq!(
        set_element_image(
            &mut harness.world,
            unmounted,
            harness.element,
            Some(UIElementImage::RenderTexture(target)),
        ),
        Err(UIElementImageRefusal::Handle(UIHandleRefusal::ForeignInstance))
    );
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);

    // An image something else attached stays.
    let attached = UIImageSource::Asset("catalog.png".to_owned());
    harness
        .world
        .resource_mut::<UIDocumentStore>()
        .get_mut(harness.canvas)
        .expect("the canvas is mounted")
        .live_node_mut(IMAGE)
        .expect("image node is live")
        .set_image_source(Some(attached.clone()));
    assert_eq!(harness.show(target), Err(UIElementImageRefusal::AlreadyAttached));
    assert_eq!(harness.set(None), Ok(()));
    assert_eq!(harness.drawn(), Some(attached));
    assert_eq!(harness.sources(), 0);
}

#[test]
fn a_destroyed_render_texture_gives_the_element_back_its_content() {
    let mut harness = Harness::new();
    let target = harness.target(RenderTextureFormat::Default);
    assert_eq!(harness.show(target), Ok(()));

    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.sources(), 1);

    harness.destroy(target);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);
}

#[test]
fn a_source_does_not_outlive_its_canvas_or_its_element() {
    let mut harness = Harness::new();
    let target = harness.target(RenderTextureFormat::Default);

    // A reload makes the element a new one, which shows nothing until a
    // script hands it an image again.
    assert_eq!(harness.show(target), Ok(()));
    let shown_before = harness.element;
    let mut reloaded = MountedUIInstance::new(built(), None);
    {
        let store = harness.world.resource_mut::<UIDocumentStore>();
        reloaded.adopt_identity_of(store.get(harness.canvas).expect("mounted"));
        harness.element = reloaded.identify(IMAGE);
        store.insert(harness.canvas, reloaded);
    }
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.sources(), 0);
    assert!(
        harness
            .world
            .resource::<UIElementImages>()
            .image(harness.canvas, shown_before)
            .is_none()
    );
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.shown(), None);

    // Something else taking the element over takes it from the script.
    assert_eq!(harness.show(target), Ok(()));
    harness
        .world
        .resource_mut::<UIDocumentStore>()
        .get_mut(harness.canvas)
        .expect("the canvas is mounted")
        .live_node_mut(IMAGE)
        .expect("image node is live")
        .set_image_source(None);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);

    // Unmounting lets go of everything the canvas showed.
    assert_eq!(harness.show(target), Ok(()));
    harness.world.resource_mut::<UIDocumentStore>().remove(harness.canvas);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);
}

#[test]
fn an_element_shows_an_uploaded_texture_until_the_texture_is_destroyed() {
    let mut harness = Harness::new();
    let target = harness.target(RenderTextureFormat::Default);
    let texture = harness.texture(RuntimeTextureFormat::RGBA8Srgb, true);

    // A texture replaces a render texture through the same source.
    assert_eq!(harness.show(target), Ok(()));
    let drawn = harness.drawn();
    assert_eq!(harness.set(Some(UIElementImage::Texture(texture))), Ok(()));
    assert_eq!(harness.drawn(), drawn);
    assert_eq!(harness.drawn(), Some(UIImageSource::Dynamic(harness.source())));
    assert_eq!(harness.sources(), 1);
    assert_eq!(harness.shown(), Some(UIElementImage::Texture(texture)));

    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.shown(), Some(UIElementImage::Texture(texture)));

    harness.destroy_texture(texture);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);
}

#[test]
fn a_texture_paint_cannot_show_is_refused() {
    let mut harness = Harness::new();
    let destroyed = harness.texture(RuntimeTextureFormat::RGBA8Srgb, true);
    harness.destroy_texture(destroyed);
    let linear = harness.texture(RuntimeTextureFormat::RGBA8, true);
    let half = harness.texture(RuntimeTextureFormat::RGBA16F, true);
    let pending = harness.texture(RuntimeTextureFormat::RGBA8Srgb, false);
    for (bits, refusal) in [
        (destroyed, UIElementImageRefusal::UnknownTexture),
        (linear, UIElementImageRefusal::UnsupportedFormat),
        (half, UIElementImageRefusal::UnsupportedFormat),
        (pending, UIElementImageRefusal::NotUploaded),
    ] {
        assert_eq!(harness.set(Some(UIElementImage::Texture(bits))), Err(refusal));
    }
    harness.world.remove_resource::<RuntimeTextureRegistry>();
    assert_eq!(
        harness.set(Some(UIElementImage::Texture(pending))),
        Err(UIElementImageRefusal::UnknownTexture)
    );
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);
}
