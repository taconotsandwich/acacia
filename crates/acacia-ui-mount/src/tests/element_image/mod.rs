//! A script hands an element a render texture or a runtime texture to show,
//! and takes it back.
//!
//! Nothing here draws: what is pinned is which source the element draws, the
//! refusals, and that a source never outlives the element, the canvas or the
//! texture it belongs to.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_gpu::{GpuTextureId, RenderTextureRegistry, RuntimeTextureRegistry, TextureFormat, TextureStore};
use acacia_node::NodeAsset;
use acacia_rhi::Handle;
use acacia_ui_core::DomTree;
use acacia_ui_paint::{UIDynamicImageSources, UIDynamicSourceId, UIImageSource};

use super::{UIElementImage, UIElementImageRefusal, UIElementImages, set_element_image, ui_element_image_system};
use crate::mounted::{MountedUIInstance, UIDocumentStore, UIHandleRefusal};

/// A body holding one image element.
fn built() -> Arc<NodeAsset> {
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
    node: Entity,
    element: Entity,
}

impl Harness {
    fn new() -> Self {
        let mut world = World::new();
        let canvas = world.spawn();
        let instance = MountedUIInstance::mount(&mut world, canvas, built(), None);
        let node = instance.query_selector(&world, "img").expect("document has an img");
        let element = node;
        let mut store = UIDocumentStore::new();
        store.insert(canvas, instance);
        world.insert_resource(store);
        world.insert_resource(RenderTextureRegistry::new());
        world.insert_resource(RuntimeTextureRegistry::new());
        Self {
            world,
            canvas,
            node,
            element,
        }
    }

    fn target(&mut self, format: TextureFormat) -> u64 {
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
    fn texture(&mut self, format: TextureFormat, uploaded: bool) -> u64 {
        let mut registry = self.world.resource_mut::<RuntimeTextureRegistry>();
        let handle = registry
            .create(4, 2, format, &acacia_rhi::GraphicsLimits::default())
            .expect("a texture with area is created");
        if uploaded {
            acacia_gpu::engine::RuntimeTextureState::of_mut(
                registry.get_mut(handle).expect("the texture was just created"),
            )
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
        let node = instance.resolve(&self.world, self.element).ok()?;
        self.world
            .get::<crate::components::UILayoutState>(node)?
            .image_source
            .clone()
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
    let target = harness.target(TextureFormat::Rgba8UnormSrgb);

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
    let first = harness.target(TextureFormat::Rgba8UnormSrgb);
    let second = harness.target(TextureFormat::Rgba8UnormSrgb);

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
    let destroyed = harness.target(TextureFormat::Rgba8UnormSrgb);
    harness.destroy(destroyed);
    assert_eq!(
        harness.show(destroyed),
        Err(UIElementImageRefusal::UnknownRenderTexture)
    );
    let hdr = harness.target(TextureFormat::Rgba16Float);
    assert_eq!(harness.show(hdr), Err(UIElementImageRefusal::UnsupportedFormat));
    assert_eq!(harness.drawn(), None);

    let target = harness.target(TextureFormat::Rgba8UnormSrgb);
    let stale = Entity::new(harness.element.index(), harness.element.generation() + 1);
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
    let node = harness.node;
    UIDocumentStore::with_instance_mut(&mut harness.world, harness.canvas, |world, instance| {
        instance.set_image_source_slot(world, node, Some(attached.clone()));
    });
    assert_eq!(harness.show(target), Err(UIElementImageRefusal::AlreadyAttached));
    assert_eq!(harness.set(None), Ok(()));
    assert_eq!(harness.drawn(), Some(attached));
    assert_eq!(harness.sources(), 0);
}

#[test]
fn a_destroyed_render_texture_gives_the_element_back_its_content() {
    let mut harness = Harness::new();
    let target = harness.target(TextureFormat::Rgba8UnormSrgb);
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
    let target = harness.target(TextureFormat::Rgba8UnormSrgb);

    // A reload makes the element a new one, which shows nothing until a
    // script hands it an image again.
    assert_eq!(harness.show(target), Ok(()));
    let shown_before = harness.element;
    let prev_gen = harness
        .world
        .resource::<UIDocumentStore>()
        .get(harness.canvas)
        .expect("mounted")
        .generation();
    UIDocumentStore::unmount(&mut harness.world, harness.canvas);
    let mut reloaded = MountedUIInstance::mount(&mut harness.world, harness.canvas, built(), None);
    reloaded.generation = prev_gen + 1;
    let new_node = reloaded
        .query_selector(&harness.world, "img")
        .expect("document has an img");
    harness.node = new_node;
    harness.element = new_node;
    UIDocumentStore::mount(&mut harness.world, harness.canvas, reloaded);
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
    let node = harness.node;
    UIDocumentStore::with_instance_mut(&mut harness.world, harness.canvas, |world, instance| {
        instance.set_image_source_slot(world, node, None);
    });
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);

    // Unmounting lets go of everything the canvas showed.
    assert_eq!(harness.show(target), Ok(()));
    UIDocumentStore::unmount(&mut harness.world, harness.canvas);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);
}

#[test]
fn an_element_shows_an_uploaded_texture_until_the_texture_is_destroyed() {
    let mut harness = Harness::new();
    let target = harness.target(TextureFormat::Rgba8UnormSrgb);
    let texture = harness.texture(TextureFormat::Rgba8UnormSrgb, true);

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
    let destroyed = harness.texture(TextureFormat::Rgba8UnormSrgb, true);
    harness.destroy_texture(destroyed);
    let linear = harness.texture(TextureFormat::Rgba8Unorm, true);
    let half = harness.texture(TextureFormat::Rgba16Float, true);
    let pending = harness.texture(TextureFormat::Rgba8UnormSrgb, false);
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
