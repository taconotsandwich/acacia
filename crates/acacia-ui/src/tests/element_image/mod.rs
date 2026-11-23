//! A script hands an element a render texture to show, and takes it back.
//!
//! Nothing here draws: what is pinned is which source the element draws, the
//! refusals, and that a source never outlives the element, the canvas or the
//! render texture it belongs to.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_gpu::{RenderTextureFormat, RenderTextureRegistry};
use acacia_ui_core::{CompiledUiDocument, DomTree};
use acacia_ui_paint::{UiDynamicImageSources, UiDynamicSourceId, UiImageSource};

use super::{
    UiElementImage, UiElementImageRefusal, UiElementImages, set_element_image,
    ui_element_image_system,
};
use crate::UiElementId;
use crate::mounted::{MountedUiInstance, UiDocumentStore, UiHandleRefusal};

/// The node of the one element the document holds.
const IMAGE: u32 = 2;

/// A body holding one image element.
fn built() -> Arc<CompiledUiDocument> {
    let mut dom = DomTree::new();
    let root = dom.root;
    let body = dom.add_node(root, "body");
    dom.add_node(body, "img");
    Arc::new(crate::tests::from_dom(dom, Vec::new()))
}

/// One mounted canvas, an empty render texture registry and no GPU.
struct Harness {
    world: World,
    canvas: Entity,
    element: UiElementId,
}

impl Harness {
    fn new() -> Self {
        let mut world = World::new();
        let canvas = world.spawn();
        let instance = MountedUiInstance::new(built(), None);
        let element = instance.identify(IMAGE);
        let mut store = UiDocumentStore::new();
        store.insert(canvas, instance);
        world.insert_resource(store);
        world.insert_resource(RenderTextureRegistry::new());
        Self {
            world,
            canvas,
            element,
        }
    }

    fn target(&mut self, format: RenderTextureFormat) -> u64 {
        self.world
            .resource_mut::<RenderTextureRegistry>()
            .create(4, 2, format)
            .expect("a render texture with area is created")
            .to_bits()
    }

    fn destroy(&mut self, bits: u64) {
        assert!(
            self.world
                .resource_mut::<RenderTextureRegistry>()
                .destroy(acacia_gpu::Handle::from_bits(bits))
        );
    }

    fn set(&mut self, image: Option<UiElementImage>) -> Result<(), UiElementImageRefusal> {
        set_element_image(&mut self.world, self.canvas, self.element, image)
    }

    fn show(&mut self, bits: u64) -> Result<(), UiElementImageRefusal> {
        self.set(Some(UiElementImage::RenderTexture(bits)))
    }

    /// What the element draws in place of its content.
    fn drawn(&self) -> Option<UiImageSource> {
        let store = self.world.resource::<UiDocumentStore>();
        let instance = store.get(self.canvas)?;
        let node = instance.resolve(self.element).ok()?;
        instance.nodes[node as usize].image_source.clone()
    }

    fn source(&self) -> UiDynamicSourceId {
        let store = self.world.resource::<UiDocumentStore>();
        let instance = store.get(self.canvas).expect("the canvas is mounted");
        UiDynamicSourceId::new(instance.target_window, self.element)
    }

    fn sources(&self) -> usize {
        self.world
            .get_resource::<UiDynamicImageSources>()
            .map_or(0, |sources| sources.len())
    }

    fn shown(&self) -> Option<UiElementImage> {
        self.world
            .get_resource::<UiElementImages>()
            .and_then(|images| images.image(self.canvas, self.element))
    }
}

#[test]
fn an_element_shows_a_render_texture_until_it_is_cleared() {
    let mut harness = Harness::new();
    let target = harness.target(RenderTextureFormat::Default);

    assert_eq!(harness.show(target), Ok(()));
    let source = harness.source();
    assert_eq!(harness.drawn(), Some(UiImageSource::Dynamic(source)));
    assert_eq!(harness.sources(), 1);
    assert_eq!(harness.shown(), Some(UiElementImage::RenderTexture(target)));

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
    assert_eq!(harness.shown(), Some(UiElementImage::RenderTexture(second)));
}

#[test]
fn refusals_leave_the_element_as_it_was() {
    let mut harness = Harness::new();
    let destroyed = harness.target(RenderTextureFormat::Default);
    harness.destroy(destroyed);
    assert_eq!(
        harness.show(destroyed),
        Err(UiElementImageRefusal::UnknownRenderTexture)
    );
    let hdr = harness.target(RenderTextureFormat::RGBA16Float);
    assert_eq!(
        harness.show(hdr),
        Err(UiElementImageRefusal::UnsupportedFormat)
    );
    assert_eq!(harness.drawn(), None);

    let target = harness.target(RenderTextureFormat::Default);
    let stale = UiElementId::new(harness.element.slot, harness.element.generation + 1);
    assert_eq!(
        set_element_image(
            &mut harness.world,
            harness.canvas,
            stale,
            Some(UiElementImage::RenderTexture(target)),
        ),
        Err(UiElementImageRefusal::Handle(UiHandleRefusal::Stale))
    );
    let unmounted = harness.world.spawn();
    assert_eq!(
        set_element_image(
            &mut harness.world,
            unmounted,
            harness.element,
            Some(UiElementImage::RenderTexture(target)),
        ),
        Err(UiElementImageRefusal::Handle(
            UiHandleRefusal::ForeignInstance
        ))
    );
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);

    // An image something else attached stays.
    let attached = UiImageSource::Asset("catalog.png".to_owned());
    harness
        .world
        .resource_mut::<UiDocumentStore>()
        .get_mut(harness.canvas)
        .expect("the canvas is mounted")
        .set_image_source_at(IMAGE, Some(attached.clone()));
    assert_eq!(
        harness.show(target),
        Err(UiElementImageRefusal::AlreadyAttached)
    );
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
    let mut reloaded = MountedUiInstance::new(built(), None);
    {
        let store = harness.world.resource_mut::<UiDocumentStore>();
        reloaded.adopt_identity_of(store.get(harness.canvas).expect("mounted"));
        harness.element = reloaded.identify(IMAGE);
        store.insert(harness.canvas, reloaded);
    }
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.sources(), 0);
    assert!(
        harness
            .world
            .resource::<UiElementImages>()
            .image(harness.canvas, shown_before)
            .is_none()
    );
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.shown(), None);

    // Something else taking the element over takes it from the script.
    assert_eq!(harness.show(target), Ok(()));
    harness
        .world
        .resource_mut::<UiDocumentStore>()
        .get_mut(harness.canvas)
        .expect("the canvas is mounted")
        .set_image_source_at(IMAGE, None);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);

    // Unmounting lets go of everything the canvas showed.
    assert_eq!(harness.show(target), Ok(()));
    harness
        .world
        .resource_mut::<UiDocumentStore>()
        .remove(harness.canvas);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);
}
