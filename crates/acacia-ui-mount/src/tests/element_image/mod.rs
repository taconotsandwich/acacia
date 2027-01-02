//! A script hands an element an image to show, and takes it back.
//!
//! Nothing here draws: what is pinned is which source the element draws, the
//! refusals, and that a source never outlives the element, the canvas or the
//! texture it belongs to.

mod image;

use acacia_core::engine::EntityBits;
use std::sync::{Arc, Weak};

use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, AssetRef, Entity};
use acacia_ecs::World;
use acacia_gpu::{GpuTextureId, RuntimeRenderTextureRegistry, RuntimeTextureRegistry, TextureFormat, TextureStore};
use acacia_image::Texture;
use acacia_node::NodeAsset;
use acacia_render::render_texture_asset::RenderTexture;
use acacia_rhi::Handle;
use acacia_ui_core::DomTree;
use acacia_ui_paint::{UIDynamicImageSources, UIDynamicSourceFormat, UIDynamicSourceId, UIImageSource};

use super::{
    Drawn, Shown, UIElementImageRefusal, UIElementImages, UIImage, element_image, retains_exchange, set_element_image,
    set_element_rgba8_image, ui_element_image_system,
};
use crate::mounted::{MountedUIInstance, UIDocumentStore, UIHandleRefusal};

/// The image of the render texture with handle `bits`.
fn render(bits: u64) -> UIImage {
    UIImage::from(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(bits)))
}

/// The image of the runtime texture with handle `bits`.
fn runtime(bits: u64) -> UIImage {
    UIImage::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(bits)))
}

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
        world.insert_resource(RuntimeRenderTextureRegistry::new());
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
            .resource_mut::<RuntimeRenderTextureRegistry>()
            .create(4, 2, format)
            .expect("a render texture with area is created")
            .value()
    }

    fn destroy(&mut self, bits: u64) {
        assert!(
            self.world
                .resource_mut::<RuntimeRenderTextureRegistry>()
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

    fn set(&mut self, image: UIImage) -> Result<(), UIElementImageRefusal> {
        set_element_image(&mut self.world, self.canvas, self.element, image)
    }

    fn show(&mut self, bits: u64) -> Result<(), UIElementImageRefusal> {
        self.set(render(bits))
    }

    fn clear(&mut self) -> Result<(), UIElementImageRefusal> {
        self.set(UIImage::nil())
    }

    /// Hand the element's image slot to something else, as a package does.
    fn attach(&mut self, source: Option<UIImageSource>) {
        let node = self.node;
        UIDocumentStore::with_instance_mut(&mut self.world, self.canvas, |world, instance| {
            instance.set_image_source_slot(world, node, source);
        });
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

    fn shown(&self) -> Option<UIImage> {
        self.world
            .get_resource::<UIElementImages>()
            .and_then(|images| images.image(self.canvas, self.element))
    }

    /// What the element's image is kept as while it is shown.
    fn entry(&mut self) -> &mut Shown {
        let key = (self.canvas, self.element);
        let images = self.world.resource_mut::<UIElementImages>().into_inner();
        images.shown.get_mut(&key).expect("the element shows an image")
    }

    /// The canvases an on-demand host always asks a frame for.
    fn canvases(&self) -> Vec<Entity> {
        self.world.resource::<UIElementImages>().canvases().collect()
    }

    /// What a script reads back as the element's image.
    fn read(&self) -> UIImage {
        element_image(&self.world, self.canvas, self.element)
    }
}

#[test]
fn an_element_shows_a_render_texture_until_it_is_cleared() {
    let mut harness = Harness::new();
    let target = harness.target(TextureFormat::Rgba8UnormSrgb);

    assert_eq!(harness.read(), UIImage::nil());
    assert_eq!(harness.show(target), Ok(()));
    let source = harness.source();
    assert_eq!(harness.drawn(), Some(UIImageSource::Dynamic(source)));
    assert_eq!(harness.sources(), 1);
    assert_eq!(harness.shown(), Some(render(target)));
    assert_eq!(harness.read(), render(target));

    assert_eq!(harness.clear(), Ok(()));
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);
    assert_eq!(harness.read(), UIImage::nil());

    // Clearing an element that shows nothing is not a refusal.
    assert_eq!(harness.clear(), Ok(()));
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
    assert_eq!(harness.shown(), Some(render(second)));
}

#[test]
fn refusals_leave_the_element_as_it_was() {
    let mut harness = Harness::new();
    let target = harness.target(TextureFormat::Rgba8UnormSrgb);
    let stale = Entity::new(harness.element.index(), harness.element.generation() + 1);
    assert_eq!(
        set_element_image(&mut harness.world, harness.canvas, stale, render(target)),
        Err(UIElementImageRefusal::Handle(UIHandleRefusal::Stale))
    );
    let unmounted = harness.world.spawn();
    assert_eq!(
        set_element_image(&mut harness.world, unmounted, harness.element, render(target)),
        Err(UIElementImageRefusal::Handle(UIHandleRefusal::ForeignInstance))
    );
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);

    // An image something else attached stays, whatever the script hands.
    let attached = UIImageSource::Key("catalog.png".to_owned());
    harness.attach(Some(attached.clone()));
    assert_eq!(harness.show(target), Err(UIElementImageRefusal::AlreadyAttached));
    let asset = UIImage::from(AssetRef::<Texture>::new(AssetId::new()));
    assert_eq!(harness.set(asset), Err(UIElementImageRefusal::AlreadyAttached));
    assert_eq!(harness.clear(), Ok(()));
    assert_eq!(harness.drawn(), Some(attached));
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.read(), UIImage::nil());
}

#[test]
fn a_texture_is_not_checked_when_it_is_handed_over() {
    let mut harness = Harness::new();
    let destroyed = harness.target(TextureFormat::Rgba8UnormSrgb);
    harness.destroy(destroyed);
    let hdr = harness.target(TextureFormat::Rgba16Float);

    // What the texture is shows when it is drawn: an image the element
    // cannot draw draws nothing there, and is not refused here.
    assert_eq!(harness.show(hdr), Ok(()));
    assert_eq!(harness.drawn(), Some(UIImageSource::Dynamic(harness.source())));
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.shown(), Some(render(hdr)));

    // A destroyed texture is handed over too, and let go of before paint.
    assert_eq!(harness.show(destroyed), Ok(()));
    assert_eq!(harness.shown(), Some(render(destroyed)));
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);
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
    harness.attach(None);
    assert_eq!(harness.read(), UIImage::nil());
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
    assert_eq!(harness.set(runtime(texture)), Ok(()));
    assert_eq!(harness.drawn(), drawn);
    assert_eq!(harness.drawn(), Some(UIImageSource::Dynamic(harness.source())));
    assert_eq!(harness.sources(), 1);
    assert_eq!(harness.shown(), Some(runtime(texture)));

    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.shown(), Some(runtime(texture)));

    harness.destroy_texture(texture);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);
}

#[test]
fn a_runtime_texture_is_kept_until_it_is_destroyed_whatever_it_holds() {
    let mut harness = Harness::new();
    let linear = harness.texture(TextureFormat::Rgba8Unorm, true);
    let half = harness.texture(TextureFormat::Rgba16Float, true);
    let pending = harness.texture(TextureFormat::Rgba8UnormSrgb, false);
    for bits in [linear, half, pending] {
        assert_eq!(harness.set(runtime(bits)), Ok(()));
        ui_element_image_system(&mut harness.world);
        assert_eq!(harness.shown(), Some(runtime(bits)));
        assert_eq!(harness.sources(), 1);
    }

    // Without the registry no runtime texture is live.
    harness.world.remove_resource::<RuntimeTextureRegistry>();
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.shown(), None);
}

#[test]
fn an_imported_texture_is_drawn_by_its_asset_id() {
    let mut harness = Harness::new();
    let id = AssetId::new();
    let asset = UIImage::from(AssetRef::<Texture>::new(id));
    let target = harness.target(TextureFormat::Rgba8UnormSrgb);

    assert_eq!(harness.set(asset), Ok(()));
    assert_eq!(harness.drawn(), Some(UIImageSource::Id(id)));
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.read(), asset);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.read(), asset);

    // A texture the element copies takes a source of its own, and gives it
    // back when a catalog image replaces it.
    assert_eq!(harness.show(target), Ok(()));
    assert_eq!(harness.drawn(), Some(UIImageSource::Dynamic(harness.source())));
    assert_eq!(harness.sources(), 1);
    let other = AssetId::new();
    let replacement = UIImage::from(AssetRef::<Texture>::new(other));
    assert_eq!(harness.set(replacement), Ok(()));
    assert_eq!(harness.drawn(), Some(UIImageSource::Id(other)));
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.read(), replacement);

    assert_eq!(harness.clear(), Ok(()));
    assert_eq!(harness.drawn(), None);
    assert_eq!(harness.shown(), None);
}

#[test]
fn a_catalog_image_something_else_replaces_is_let_go() {
    let mut harness = Harness::new();
    let asset = UIImage::from(AssetRef::<Texture>::new(AssetId::new()));
    assert_eq!(harness.set(asset), Ok(()));

    harness.attach(Some(UIImageSource::Key("catalog.png".to_owned())));
    assert_eq!(harness.read(), UIImage::nil());
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.shown(), None);
    assert_eq!(harness.drawn(), Some(UIImageSource::Key("catalog.png".to_owned())));
}

#[test]
fn a_render_texture_asset_is_copied_like_the_texture_it_draws_into() {
    let mut harness = Harness::new();
    let image = UIImage::from(AssetRef::<RenderTexture>::new(AssetId::new()));
    assert_eq!(harness.set(image), Ok(()));
    assert_eq!(harness.drawn(), Some(UIImageSource::Dynamic(harness.source())));
    assert_eq!(harness.sources(), 1);

    // The asset may load later, so an unloaded one stays handed over.
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.shown(), Some(image));
}

#[test]
fn the_same_image_set_again_keeps_its_report_and_its_copy() {
    let mut harness = Harness::new();
    let first = harness.target(TextureFormat::Rgba8UnormSrgb);
    let second = harness.target(TextureFormat::Rgba8UnormSrgb);
    assert_eq!(harness.show(first), Ok(()));
    harness.entry().report(&"it cannot be drawn");
    harness.entry().revision = 3;

    assert_eq!(harness.show(first), Ok(()));
    assert!(harness.entry().reported, "one report for this element and image");
    assert_eq!(harness.entry().revision, 3, "the image keeps its copy");

    assert_eq!(harness.show(second), Ok(()));
    assert!(!harness.entry().reported, "another image has a report of its own");
    assert_eq!(harness.entry().revision, 0, "another image has no copy yet");
}

#[test]
fn a_source_is_registered_only_while_its_image_has_a_copy() {
    let mut harness = Harness::new();
    let target = harness.target(TextureFormat::Rgba8UnormSrgb);
    assert_eq!(harness.show(target), Ok(()));
    let source = harness.source();
    let mut sources = harness.world.remove_resource::<UIDynamicImageSources>().unwrap();

    harness.entry().offer(source, &mut sources);
    assert!(!sources.contains(source), "no copy was made yet");

    harness.entry().revision = 3;
    harness.entry().offer(source, &mut sources);
    assert_eq!(sources.format(source), Some(UIDynamicSourceFormat::Texture));

    harness.entry().drop_copies();
    harness.entry().offer(source, &mut sources);
    assert!(!sources.contains(source), "its copies were let go of");
}

#[test]
fn a_canvas_is_named_while_an_element_of_it_copies_its_image() {
    let mut harness = Harness::new();
    let target = harness.target(TextureFormat::Rgba8UnormSrgb);
    let texture = harness.texture(TextureFormat::Rgba8UnormSrgb, true);
    let asset = UIImage::from(AssetRef::<Texture>::new(AssetId::new()));
    let copied = [
        render(target),
        runtime(texture),
        UIImage::from(AssetRef::<RenderTexture>::new(AssetId::new())),
    ];
    for image in copied {
        assert_eq!(harness.set(image), Ok(()));
        assert_eq!(harness.canvases(), [harness.canvas], "{image:?}");
        assert_eq!(harness.set(asset), Ok(()));
        assert_eq!(harness.canvases(), [], "a texture asset is not copied");
    }

    assert_eq!(harness.show(target), Ok(()));
    assert_eq!(harness.clear(), Ok(()));
    assert_eq!(harness.canvases(), []);

    // A destroyed texture is let go of by the frame its canvas is named for.
    assert_eq!(harness.set(runtime(texture)), Ok(()));
    harness.destroy_texture(texture);
    assert_eq!(harness.canvases(), [harness.canvas]);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.canvases(), []);
}

#[cfg(feature = "rendering2d")]
#[test]
fn a_sprite_is_drawn_by_its_asset_id() {
    let mut harness = Harness::new();
    let id = AssetId::new();
    let sprite = UIImage::from(AssetRef::<acacia_render2d::Sprite>::new(id));
    assert_eq!(harness.set(sprite), Ok(()));
    assert_eq!(harness.drawn(), Some(UIImageSource::Id(id)));
    assert_eq!(harness.sources(), 0);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.read(), sprite);
    assert_eq!(harness.canvases(), []);
}

#[test]
fn rgba8_and_ui_image_share_slot_and_last_call_wins_in_both_orders() {
    let mut harness = Harness::new();
    let asset_id = AssetId::new();
    let catalog = UIImage::from(AssetRef::<Texture>::new(asset_id));
    let target = harness.target(TextureFormat::Rgba8UnormSrgb);
    let pixels_a: Arc<[u8]> = Arc::from([10_u8, 20, 30, 255, 40, 50, 60, 255]);
    let weak_a = Arc::downgrade(&pixels_a);

    // UIImage (catalog) -> EditorImage (RGBA8): RGBA8 wins.
    assert_eq!(harness.set(catalog), Ok(()));
    assert_eq!(harness.drawn(), Some(UIImageSource::Id(asset_id)));
    assert_eq!(harness.sources(), 0);
    assert_eq!(
        set_element_rgba8_image(&mut harness.world, harness.canvas, harness.element, 2, 1, pixels_a),
        Ok(())
    );
    let source = harness.source();
    assert_eq!(harness.drawn(), Some(UIImageSource::Dynamic(source)));
    assert_eq!(harness.sources(), 1);
    assert_eq!(
        harness.world.resource::<UIDynamicImageSources>().format(source),
        Some(UIDynamicSourceFormat::Rgba8)
    );
    assert_eq!(harness.read(), UIImage::nil());
    let images = harness.world.resource::<UIElementImages>();
    let (w, h, bytes, rev1) = images.rgba8(harness.canvas, harness.element).expect("rgba8 shown");
    assert_eq!((w, h, bytes), (2, 1, &[10_u8, 20, 30, 255, 40, 50, 60, 255][..]));
    assert!(rev1 > 0);
    drop(images);
    assert!(weak_a.upgrade().is_some());

    // EditorImage (RGBA8) -> UIImage (catalog): catalog wins, frees RGBA8 pixels and unregisters dynamic source.
    assert_eq!(harness.set(catalog), Ok(()));
    assert_eq!(harness.drawn(), Some(UIImageSource::Id(asset_id)));
    assert_eq!(harness.sources(), 0);
    assert_eq!(harness.read(), catalog);
    assert!(
        harness
            .world
            .resource::<UIElementImages>()
            .rgba8(harness.canvas, harness.element)
            .is_none()
    );
    assert!(
        weak_a.upgrade().is_none(),
        "replacing RGBA8 with a catalog UIImage must release its pixels"
    );

    // UIImage (copied render texture) -> RGBA8 -> copied render texture: last call wins both ways.
    assert_eq!(harness.show(target), Ok(()));
    assert_eq!(
        harness.world.resource::<UIDynamicImageSources>().format(source),
        Some(UIDynamicSourceFormat::Texture)
    );
    let pixels_b: Arc<[u8]> = Arc::from([1_u8, 2, 3, 255]);
    let weak_b = Arc::downgrade(&pixels_b);
    assert_eq!(
        set_element_rgba8_image(&mut harness.world, harness.canvas, harness.element, 1, 1, pixels_b),
        Ok(())
    );
    assert_eq!(
        harness.world.resource::<UIDynamicImageSources>().format(source),
        Some(UIDynamicSourceFormat::Rgba8)
    );
    assert_eq!(harness.sources(), 1);
    assert_eq!(harness.show(target), Ok(()));
    assert_eq!(
        harness.world.resource::<UIDynamicImageSources>().format(source),
        Some(UIDynamicSourceFormat::Texture)
    );
    assert_eq!(harness.sources(), 1);
    assert_eq!(harness.read(), render(target));
    assert!(
        weak_b.upgrade().is_none(),
        "replacing RGBA8 with a copied UIImage must release its pixels"
    );
}

#[test]
fn setting_equal_rgba8_image_again_keeps_its_revision_and_replacement_frees_old_pixels() {
    let mut harness = Harness::new();
    let first: Arc<[u8]> = Arc::from([9_u8, 8, 7, 255]);
    let weak_first: Weak<[u8]> = Arc::downgrade(&first);
    assert_eq!(
        set_element_rgba8_image(&mut harness.world, harness.canvas, harness.element, 1, 1, first),
        Ok(())
    );
    let rev1 = harness
        .world
        .resource::<UIElementImages>()
        .rgba8(harness.canvas, harness.element)
        .unwrap()
        .3;

    // Identical bytes in a fresh buffer must not bump the upload revision.
    let duplicate: Arc<[u8]> = Arc::from([9_u8, 8, 7, 255]);
    assert_eq!(
        set_element_rgba8_image(&mut harness.world, harness.canvas, harness.element, 1, 1, duplicate),
        Ok(())
    );
    let rev2 = harness
        .world
        .resource::<UIElementImages>()
        .rgba8(harness.canvas, harness.element)
        .unwrap()
        .3;
    assert_eq!(rev2, rev1, "repeating equal RGBA8 pixels must not re-upload");

    // Different pixels bump the revision and free the previous buffer.
    let second: Arc<[u8]> = Arc::from([1_u8, 2, 3, 255]);
    assert_eq!(
        set_element_rgba8_image(&mut harness.world, harness.canvas, harness.element, 1, 1, second),
        Ok(())
    );
    let rev3 = harness
        .world
        .resource::<UIElementImages>()
        .rgba8(harness.canvas, harness.element)
        .unwrap()
        .3;
    assert!(rev3 > rev1);
    assert!(weak_first.upgrade().is_none(), "replaced RGBA8 buffer must be freed");
}

#[test]
fn rgba8_image_frees_pixels_and_dynamic_source_on_clear_removal_unmount_and_reload() {
    let mut harness = Harness::new();

    // 1. Clearing via UIImage::nil() releases pixels and unregisters dynamic source.
    let clear_pixels: Arc<[u8]> = Arc::from([10_u8, 20, 30, 255]);
    let weak_clear = Arc::downgrade(&clear_pixels);
    assert_eq!(
        set_element_rgba8_image(&mut harness.world, harness.canvas, harness.element, 1, 1, clear_pixels),
        Ok(())
    );
    assert_eq!(harness.sources(), 1);
    assert_eq!(harness.clear(), Ok(()));
    assert_eq!(harness.sources(), 0);
    assert!(weak_clear.upgrade().is_none());

    // 2. Document reload / script reload replaces mounted elements: cleanup frees pixels & source.
    let reload_pixels: Arc<[u8]> = Arc::from([40_u8, 50, 60, 255]);
    let weak_reload = Arc::downgrade(&reload_pixels);
    assert_eq!(
        set_element_rgba8_image(&mut harness.world, harness.canvas, harness.element, 1, 1, reload_pixels),
        Ok(())
    );
    assert_eq!(harness.sources(), 1);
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
    assert!(weak_reload.upgrade().is_none());

    // 3. Unmounting canvas (window close / session restart) frees pixels & source.
    let unmount_pixels: Arc<[u8]> = Arc::from([70_u8, 80, 90, 255]);
    let weak_unmount = Arc::downgrade(&unmount_pixels);
    assert_eq!(
        set_element_rgba8_image(
            &mut harness.world,
            harness.canvas,
            harness.element,
            1,
            1,
            unmount_pixels
        ),
        Ok(())
    );
    assert_eq!(harness.sources(), 1);
    UIDocumentStore::unmount(&mut harness.world, harness.canvas);
    ui_element_image_system(&mut harness.world);
    assert_eq!(harness.sources(), 0);
    assert!(weak_unmount.upgrade().is_none());
}

#[test]
fn rgba8_image_refuses_invalid_dimensions_length_and_foreign_attachment() {
    let mut harness = Harness::new();
    assert_eq!(
        set_element_rgba8_image(&mut harness.world, harness.canvas, harness.element, 0, 1, Arc::from([])),
        Err(UIElementImageRefusal::InvalidRgba8)
    );
    assert_eq!(
        set_element_rgba8_image(&mut harness.world, harness.canvas, harness.element, 1, 0, Arc::from([])),
        Err(UIElementImageRefusal::InvalidRgba8)
    );
    assert_eq!(
        set_element_rgba8_image(
            &mut harness.world,
            harness.canvas,
            harness.element,
            2,
            2,
            Arc::from([0_u8; 12])
        ),
        Err(UIElementImageRefusal::InvalidRgba8)
    );
    assert_eq!(harness.sources(), 0);

    let attached = UIImageSource::Key("catalog.png".to_owned());
    harness.attach(Some(attached.clone()));
    assert_eq!(
        set_element_rgba8_image(
            &mut harness.world,
            harness.canvas,
            harness.element,
            1,
            1,
            Arc::from([255_u8, 0, 0, 255])
        ),
        Err(UIElementImageRefusal::AlreadyAttached)
    );
    assert_eq!(harness.drawn(), Some(attached));
    assert_eq!(harness.sources(), 0);
}

#[test]
fn retains_exchange_only_when_switching_between_copied_images() {
    let source = UIDynamicSourceId::new(acacia_core::engine::window_id_from_raw(1), Entity::new(1, 1));
    let copied = Drawn::Copied(source);
    let catalog = Drawn::Catalog(AssetId::new());
    let rgba8 = Drawn::Rgba8(source);

    assert!(retains_exchange(copied, copied));
    assert!(!retains_exchange(copied, catalog));
    assert!(!retains_exchange(copied, rgba8));
    assert!(!retains_exchange(catalog, copied));
    assert!(!retains_exchange(rgba8, copied));
    assert!(!retains_exchange(catalog, catalog));
}

#[test]
fn replacing_a_copied_image_with_another_clears_revision_and_keeps_its_source() {
    let mut harness = Harness::new();
    let first = harness.target(TextureFormat::Rgba8UnormSrgb);
    let second = harness.target(TextureFormat::Rgba8UnormSrgb);
    assert_eq!(harness.show(first), Ok(()));
    let source = harness.source();
    harness.entry().revision = 5;
    harness.entry().report(&"earlier failure");

    assert_eq!(harness.show(second), Ok(()));
    assert_eq!(harness.drawn(), Some(UIImageSource::Dynamic(source)));
    assert_eq!(harness.entry().revision, 0);
    assert!(!harness.entry().reported);

    let mut sources = harness.world.remove_resource::<UIDynamicImageSources>().unwrap();
    harness.entry().offer(source, &mut sources);
    assert!(
        !sources.contains(source),
        "a switched image with revision 0 must stay unregistered until copied"
    );
}
