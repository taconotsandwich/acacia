//! Canvases drawn into a render texture, and render textures and runtime
//! textures shown in an element of a canvas.

use acacia_core::engine::EntityBits;
use std::collections::HashMap;
use std::sync::{Mutex, mpsc};

use acacia_app::{SortLayer, SortOrder};
use acacia_binary::{Table, Value};
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{Asset, AssetId, AssetRef, Entity};
use acacia_ecs::World;
use acacia_gpu::{
    GpuDevice, RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, RuntimeTextureRegistry,
    TextureFormat as GpuTextureFormat, TextureStore,
};
use acacia_loader::{AssetError, AssetProvider, AssetServer, CatalogEntry, DevelopmentCatalog, GroupDescriptor};
use acacia_render::render_texture_asset::{RenderTexture, RenderTextureAssetLoader};
use acacia_render::{CameraViewport, CameraViewportProviders};
use acacia_rhi::{Handle, TextureFormat};
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode};
use acacia_ui_mount::{UIDocumentStore, UIImage, set_element_image, ui_element_image_pump, ui_element_image_system};
use acacia_ui_paint::batch::{UIOverlayDrawList, UIScreenCameraDrawList, UIWorldSpaceDrawList};
use acacia_ui_paint::{
    UIDrawList, UIDynamicFramePumps, UIDynamicFrameSink, UIDynamicImageSources, UIDynamicSourceId, UIGpuBuffers,
    UIPipelines, ui_gpu_upload_system,
};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};
use {
    acacia_ui_draw::ui_paint_system, acacia_ui_mount::systems::UIFrameContext,
    acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig,
    acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc,
    acacia_ui_mount::systems::layout::ui_layout_system, acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system, acacia_ui_mount::systems::ui_frame_context_system,
};

use super::{CanvasMode, SIZE, assert_pixel, configured_world, gallery, render_prepared};

const OUTPUT: TextureFormat = TextureFormat::Rgba8Unorm;

/// The camera the modes draw a screen-camera canvas for.
fn camera() -> Entity {
    Entity::new(100, 1)
}

/// The render texture the camera draws into, by its handle's bits.
struct Target(u64);
impl acacia_ecs::Resource for Target {}

fn whole_viewport(world: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
    if world.get_resource::<Target>().is_some() {
        viewports.insert(camera(), CameraViewport::FULL);
    }
}

fn drawn_into(world: &World, targets: &mut HashMap<Entity, u64>) {
    if let Some(target) = world.get_resource::<Target>() {
        targets.insert(camera(), target.0);
    }
}

/// A canvas laid out for a camera that draws into a 64x32 render texture,
/// on a window twice as tall at twice the scale, holding a red box 8px from
/// the corner, 32px across and 16px down.
fn texture_canvas() -> World {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_document(
        "render-texture-canvas.html",
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#box { position: absolute; left: 8px; top: 8px; width: 32px; height: 16px; background-color: rgb(255, 0, 0); }
</style></head><body><div id="box"></div></body></html>"#,
        &manifest,
    )
    .unwrap();
    let mut world = World::new();
    world.insert_resource(WindowState {
        width: SIZE,
        height: SIZE,
        scale_factor: 2.0,
        ..Default::default()
    });
    let mut targets = RuntimeRenderTextureRegistry::new();
    let target = targets
        .create(SIZE, SIZE / 2, GpuTextureFormat::Rgba8UnormSrgb)
        .expect("a render texture with area is created");
    world.insert_resource(targets);
    world.insert_resource(Target(target.value()));
    let mut providers = CameraViewportProviders::new();
    providers.register_viewport_provider(whole_viewport);
    providers.register_target_texture_provider(drawn_into);
    world.insert_resource(providers);
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_text::FontSystem::new());
    world.insert_resource(acacia_text::GlyphAtlas::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let canvas = world.spawn();
    let state = build_canvas_state_from_doc(
        &mut world,
        canvas,
        &compiled,
        None,
        UICanvasBuildConfig {
            mode: RenderMode::ScreenSpaceCamera,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: Some(camera()),
            world_placement: None,
            reference_resolution: [SIZE as f32; 2],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 1.0,
            world_size: [1.0; 2],
            depth_test: false,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    world.resource_mut::<UIDocumentStore>().insert(canvas, state);
    settle(&mut world);
    world
}

fn settle(world: &mut World) {
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_paint_system(world);
}

/// A CSS pixel of a canvas drawn into a render texture is one of the
/// texture's pixels, whatever the scale of the window the canvas names.
#[test]
fn a_canvas_drawn_into_a_render_texture_draws_in_its_pixels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut laid_out = texture_canvas();
    let list = laid_out.remove_resource::<UIDrawList>().unwrap();
    let entries = laid_out.remove_resource::<UIScreenCameraDrawList>().unwrap();
    let [entry] = entries.entries.as_slice() else {
        panic!("one canvas is drawn for the camera");
    };
    assert_eq!(entry.layout_size, [SIZE as f32, SIZE as f32 / 2.0]);
    let screen_rect = Some([0, 0, SIZE as i32, SIZE as i32 / 2]);
    assert_eq!(entry.screen_rect, screen_rect);
    let mode = CanvasMode::Camera { screen_rect };
    let (world, feature) = configured_world(&gpu, list, OUTPUT, mode, |world| {
        world.insert_resource(laid_out.remove_resource::<WindowState>().unwrap());
        world.insert_resource(entries);
    });
    let pixels = render_prepared(&gpu, &world, feature.as_ref(), OUTPUT, mode, [SIZE, SIZE / 2]);
    // The box is texture [8, 40] across and [8, 24] down.
    assert_pixel(&pixels, [24, 16], [255, 0, 0, 255], 1);
    assert_pixel(&pixels, [44, 16], [0, 0, 0, 255], 1);
    assert_pixel(&pixels, [24, 28], [0, 0, 0, 255], 1);
    assert_pixel(&pixels, [4, 4], [0, 0, 0, 255], 1);
}

/// Fill a 4x2 render texture with `top` over `bottom`, as a camera drawing
/// into it would.
fn draw_into(gpu: &GpuDevice, world: &World, target: Handle<RuntimeRenderTextureEntry>, top: [u8; 4], bottom: [u8; 4]) {
    let color = world
        .resource::<RuntimeRenderTextureRegistry>()
        .get(target)
        .and_then(|target| acacia_gpu::engine::RuntimeRenderTextureState::of(target).color_texture)
        .expect("the render texture has a color target");
    let textures = world.resource::<TextureStore>();
    let pixels = [top.repeat(4), bottom.repeat(4)].concat();
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(color).unwrap(),
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        &pixels,
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(16),
            rows_per_image: Some(2),
        },
        acacia_rhi::Extent3d {
            width: 4,
            height: 2,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
}

/// The gallery's `#image` element, by its canvas and handle.
fn image_element(authored: &World) -> (Entity, Entity) {
    let store = authored.resource::<UIDocumentStore>();
    let (canvas, state) = store.iter().next().expect("the gallery canvas is mounted");
    (*canvas, state.element_handle(authored, "image").unwrap())
}

/// The world that draws the gallery `authored` holds, its `#image` element
/// showing the image it was handed from the registry, with `prepare` run
/// before that image is first copied.
fn showing(
    gpu: &GpuDevice,
    authored: &mut World,
    prepare: impl FnOnce(&mut World),
) -> (World, Box<dyn acacia_render::engine::NativeRenderFeature>) {
    settle(authored);
    let list = authored.remove_resource::<UIDrawList>().unwrap();
    configured_world(gpu, list, OUTPUT, CanvasMode::Overlay, |world| {
        authored.insert_resource(world.remove_resource::<GpuDevice>().unwrap());
        authored.insert_resource(world.remove_resource::<acacia_shader::ShaderVariantCache>().unwrap());
        authored.insert_resource(world.remove_resource::<acacia_render::RenderTargetSettings>().unwrap());
        authored.insert_resource(world.remove_resource::<acacia_render::ScreenSize>().unwrap());
        authored.insert_resource(world.remove_resource::<acacia_ui_paint::UIGpuBuffers>().unwrap());
        authored.insert_resource(world.remove_resource::<UIDrawList>().unwrap());
        if authored.get_resource::<acacia_text::GlyphAtlas>().is_none() {
            authored.insert_resource(world.remove_resource::<acacia_text::GlyphAtlas>().unwrap());
        }
        authored.insert_resource(acacia_loader::AssetServer::new());
        let mut pumps = UIDynamicFramePumps::new();
        pumps.register(ui_element_image_pump);
        authored.insert_resource(pumps);
        std::mem::swap(authored, world);
        prepare(world);
        ui_element_image_system(world);
    })
}

/// An element handed a render texture draws what the texture held when it
/// was copied, and a later copy replaces it.
#[test]
fn an_element_shows_the_render_texture_it_was_handed() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut authored = gallery::authored("", "", false, SIZE);
    let mut targets = RuntimeRenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let target = targets
        .create_with_gpu(4, 2, GpuTextureFormat::Rgba8UnormSrgb, &gpu, &mut textures)
        .expect("a render texture with area is created");
    authored.insert_resource(targets);
    authored.insert_resource(textures);
    let (canvas, element) = image_element(&authored);
    set_element_image(
        &mut authored,
        canvas,
        element,
        UIImage::from(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(
            target.value(),
        ))),
    )
    .unwrap();
    let (mut world, feature) = showing(&gpu, &mut authored, |world| {
        draw_into(&gpu, world, target, [255, 0, 0, 255], [0, 0, 255, 255]);
    });
    let draw = |world: &World| render_prepared(&gpu, world, feature.as_ref(), OUTPUT, CanvasMode::Overlay, [SIZE; 2]);
    // The 32px image stretches the texture's two rows over [8, 24] and
    // [24, 40] down.
    let shown = draw(&world);
    assert_pixel(&shown, [24, 16], [255, 0, 0, 255], 1);
    assert_pixel(&shown, [24, 32], [0, 0, 255, 255], 1);
    assert_pixel(&shown, [4, 4], [0, 0, 0, 255], 1);

    draw_into(&gpu, &world, target, [0, 255, 0, 255], [0, 255, 0, 255]);
    ui_element_image_system(&mut world);
    acacia_ui_paint::ui_gpu_upload_system(&mut world);
    let redrawn = draw(&world);
    assert_pixel(&redrawn, [24, 16], [0, 255, 0, 255], 1);
    assert_pixel(&redrawn, [24, 32], [0, 255, 0, 255], 1);
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// The image of the render texture `target`.
fn render_image(target: Handle<RuntimeRenderTextureEntry>) -> UIImage {
    UIImage::from(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(
        target.value(),
    )))
}

/// The image of the render texture asset `id`.
fn asset_image(id: AssetId) -> UIImage {
    UIImage::from(AssetRef::<RenderTexture>::new(id))
}

/// Two 4x2 render textures of `formats` in `authored`, on `gpu`.
fn two_targets(
    gpu: &GpuDevice,
    authored: &mut World,
    formats: [GpuTextureFormat; 2],
) -> [Handle<RuntimeRenderTextureEntry>; 2] {
    let mut targets = RuntimeRenderTextureRegistry::new();
    let mut textures = TextureStore::new();
    let made = formats.map(|format| {
        targets
            .create_with_gpu(4, 2, format, gpu, &mut textures)
            .expect("a render texture with area is created")
    });
    authored.insert_resource(targets);
    authored.insert_resource(textures);
    made
}

/// Everything a frame does with element images: the copy before paint, then
/// paint's upload.
fn frame(world: &mut World) {
    ui_element_image_system(world);
    ui_gpu_upload_system(world);
}

/// The revision of the copy paint holds for `element`, when it holds one.
fn held(world: &World, element: Entity) -> Option<u64> {
    let source = UIDynamicSourceId::new(PRIMARY_WINDOW_ID, element);
    let buffers = world.resource::<UIGpuBuffers>();
    assert_eq!(
        buffers.has_dynamic_source(source),
        buffers.dynamic_revision(source).is_some()
    );
    buffers.dynamic_revision(source)
}

/// Fetches nothing until the test drops the other end.
struct Unanswered(Mutex<mpsc::Receiver<()>>);

impl AssetProvider for Unanswered {
    fn can_serve(&self, _: &GroupDescriptor, _: &CatalogEntry) -> bool {
        true
    }

    fn fetch(&self, _: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
        let _ = self.0.lock().unwrap().recv();
        Err(AssetError::NotFound(entry.asset_id.to_string()))
    }
}

/// An image that cannot be drawn leaves nothing of the one before it: paint
/// lets go of that copy in the frame the image was handed over in.
#[test]
fn an_image_that_cannot_be_drawn_replaces_the_one_before_it_with_nothing() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut authored = gallery::authored("", "", false, SIZE);
    let formats = [GpuTextureFormat::Rgba8UnormSrgb, GpuTextureFormat::Rgba16Float];
    let [drawable, half_float] = two_targets(&gpu, &mut authored, formats);
    let (canvas, element) = image_element(&authored);
    set_element_image(&mut authored, canvas, element, render_image(drawable)).unwrap();

    let (mut world, feature) = showing(&gpu, &mut authored, |world| {
        draw_into(&gpu, world, drawable, RED, RED);
    });
    let draw = |world: &World| render_prepared(&gpu, world, feature.as_ref(), OUTPUT, CanvasMode::Overlay, [SIZE; 2]);

    let loading = AssetId::new();
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(loading, RenderTexture::TYPE_NAME, "loading.acaciadata", None);
    let mut server = AssetServer::new();
    server.register_loader(RenderTextureAssetLoader);
    server.add_catalog(catalog);
    // Dropped before the world, whose asset server waits for the fetch.
    let (_answer, question) = mpsc::channel();
    server.add_provider(Unanswered(Mutex::new(question)));
    world.insert_resource(server);

    let mut left = Vec::new();
    for (image, case) in [
        (render_image(half_float), "a format paint cannot sample"),
        (asset_image(AssetId::new()), "an asset no catalog lists"),
        (asset_image(loading), "an asset that is still loading"),
    ] {
        assert!(held(&world, element).is_some());
        assert_pixel(&draw(&world), [24, 16], RED, 1);
        set_element_image(&mut world, canvas, element, image).unwrap();
        frame(&mut world);
        if held(&world, element).is_some() {
            left.push(case);
        } else {
            assert_pixel(&draw(&world), [24, 16], BLACK, 1);
        }
        set_element_image(&mut world, canvas, element, render_image(drawable)).unwrap();
        frame(&mut world);
    }
    assert!(left.is_empty(), "paint still holds the image before {left:?}");
}

/// A texture that can be drawn replaces the one before it without an empty
/// frame, even while every copy of that one is still lent to paint.
#[test]
fn another_texture_is_drawn_in_the_frame_it_was_handed_over_in() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut authored = gallery::authored("", "", false, SIZE);
    let [first, second] = two_targets(&gpu, &mut authored, [GpuTextureFormat::Rgba8UnormSrgb; 2]);
    let (canvas, element) = image_element(&authored);
    set_element_image(&mut authored, canvas, element, render_image(first)).unwrap();
    let (mut world, feature) = showing(&gpu, &mut authored, |world| {
        draw_into(&gpu, world, first, RED, RED);
        draw_into(&gpu, world, second, GREEN, GREEN);
    });
    let draw = |world: &World| render_prepared(&gpu, world, feature.as_ref(), OUTPUT, CanvasMode::Overlay, [SIZE; 2]);
    assert_pixel(&draw(&world), [24, 16], RED, 1);

    let mut before = held(&world, element);
    set_element_image(&mut world, canvas, element, render_image(second)).unwrap();
    frame(&mut world);
    assert!(held(&world, element) > before, "paint holds a copy of the new image");
    assert_pixel(&draw(&world), [24, 16], GREEN, 1);

    // Paint takes copies without a submission that samples them, until the
    // element has none left to write a copy into.
    loop {
        before = held(&world, element);
        ui_element_image_system(&mut world);
        let mut buffers = world.remove_resource::<UIGpuBuffers>().unwrap();
        let pipelines = world.resource::<UIPipelines>();
        let sources = world.resource::<UIDynamicImageSources>();
        ui_element_image_pump(
            &world,
            &mut UIDynamicFrameSink::new(&gpu, pipelines.bindings(), &sources, &mut buffers),
        );
        drop((pipelines, sources));
        world.insert_resource(buffers);
        if held(&world, element) == before {
            break;
        }
    }
    set_element_image(&mut world, canvas, element, render_image(first)).unwrap();
    frame(&mut world);
    assert!(held(&world, element) > before, "paint holds a copy of the new image");
    assert_pixel(&draw(&world), [24, 16], RED, 1);
}

/// Switching a copied UI image between render textures every frame reuses the
/// element's exchange slots and paint's bind groups instead of allocating new
/// GPU textures and descriptor sets on every switch.
#[test]
fn changing_a_copied_ui_image_every_frame_reuses_exchange_slots_and_bind_groups() {
    use acacia_ui_api::UIImageSampler;
    use acacia_ui_paint::UIImageSource;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut authored = gallery::authored("", "", false, SIZE);
    let [first, second] = two_targets(&gpu, &mut authored, [GpuTextureFormat::Rgba8UnormSrgb; 2]);
    let (canvas, element) = image_element(&authored);
    set_element_image(&mut authored, canvas, element, render_image(first)).unwrap();
    let (mut world, feature) = showing(&gpu, &mut authored, |world| {
        draw_into(&gpu, world, first, RED, RED);
        draw_into(&gpu, world, second, GREEN, GREEN);
    });
    let draw = |world: &World| render_prepared(&gpu, world, feature.as_ref(), OUTPUT, CanvasMode::Overlay, [SIZE; 2]);
    let source = UIImageSource::Dynamic(UIDynamicSourceId::new(PRIMARY_WINDOW_ID, element));

    let mut smooth_bgs = Vec::new();
    let mut pixelated_bgs = Vec::new();
    let mut record_bgs = |world: &World| {
        let buffers = world.resource::<UIGpuBuffers>();
        let smooth = buffers
            .image_bind_group(&source, UIImageSampler::Smooth)
            .expect("dynamic source has a smooth bind group")
            .clone();
        let pixelated = buffers
            .image_bind_group(&source, UIImageSampler::Pixelated)
            .expect("dynamic source has a pixelated bind group")
            .clone();
        if !smooth_bgs.contains(&smooth) {
            smooth_bgs.push(smooth);
        }
        if !pixelated_bgs.contains(&pixelated) {
            pixelated_bgs.push(pixelated);
        }
    };

    assert_pixel(&draw(&world), [24, 16], RED, 1);
    record_bgs(&world);

    for step in 1..12 {
        let (target, expected) = if step % 2 == 1 { (second, GREEN) } else { (first, RED) };
        let before = held(&world, element);
        set_element_image(&mut world, canvas, element, render_image(target)).unwrap();
        frame(&mut world);
        assert!(held(&world, element) > before, "step {step} publishes a new copy");
        assert_pixel(&draw(&world), [24, 16], expected, 1);
        record_bgs(&world);
    }

    assert!(
        smooth_bgs.len() <= acacia_gpu::MAX_TEXTURE_EXCHANGE_SLOTS,
        "switching a copied UI image across 12 frames allocated {} smooth bind groups (at most {} exchange slots)",
        smooth_bgs.len(),
        acacia_gpu::MAX_TEXTURE_EXCHANGE_SLOTS,
    );
    assert!(
        pixelated_bgs.len() <= acacia_gpu::MAX_TEXTURE_EXCHANGE_SLOTS,
        "switching a copied UI image across 12 frames allocated {} pixelated bind groups (at most {} exchange slots)",
        pixelated_bgs.len(),
        acacia_gpu::MAX_TEXTURE_EXCHANGE_SLOTS,
    );

    // Switching to a different-sized render texture draws the new pixels and
    // reuses slots at the new size too.
    let wider = world
        .resource_scope::<RuntimeRenderTextureRegistry, _>(|world, mut targets| {
            let mut textures = world.resource_mut::<TextureStore>();
            targets
                .create_with_gpu(8, 4, GpuTextureFormat::Rgba8UnormSrgb, &gpu, &mut textures)
                .expect("wider render texture is created")
        })
        .unwrap();
    {
        let color = world
            .resource::<RuntimeRenderTextureRegistry>()
            .get(wider)
            .and_then(|t| acacia_gpu::engine::RuntimeRenderTextureState::of(t).color_texture)
            .unwrap();
        let textures = world.resource::<TextureStore>();
        let blue = [0u8, 0, 255, 255].repeat(8 * 4);
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: textures.texture(color).unwrap(),
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            &blue,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(32),
                rows_per_image: Some(4),
            },
            acacia_rhi::Extent3d {
                width: 8,
                height: 4,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
    }
    set_element_image(&mut world, canvas, element, render_image(wider)).unwrap();
    frame(&mut world);
    assert_pixel(&draw(&world), [24, 16], [0, 0, 255, 255], 1);
}

/// An image that stops resolving draws nothing until it resolves again. A
/// reload that fails keeps the asset that was loaded, and so its image.
#[test]
fn a_render_texture_asset_is_drawn_while_it_is_loaded() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let id = AssetId::new();
    let bytes = acacia_binary::binary_value::encode(&Value::Table(Table::from_iter([
        ("width".into(), Value::Integer(4)),
        ("height".into(), Value::Integer(2)),
        ("format".into(), Value::Integer(0)),
    ])))
    .unwrap();
    let mut authored = gallery::authored("", "", false, SIZE);
    authored.insert_resource(RuntimeRenderTextureRegistry::new());
    authored.insert_resource(TextureStore::new());
    let (canvas, element) = image_element(&authored);
    set_element_image(&mut authored, canvas, element, asset_image(id)).unwrap();
    let mut server = AssetServer::new();
    server.register_loader(RenderTextureAssetLoader);
    let _loaded = server.load_from_bytes::<RenderTexture>(id, &bytes);
    let (mut world, _) = showing(&gpu, &mut authored, |world| world.insert_resource(server));
    let first = held(&world, element);
    assert!(first.is_some());

    let reloaded = world.resource::<AssetServer>().perform_reload(id, b"no render texture");
    assert!(reloaded.is_err());
    frame(&mut world);
    assert!(held(&world, element) > first, "the loaded asset is still copied");

    assert!(world.resource::<AssetServer>().release(id));
    frame(&mut world);
    assert_eq!(held(&world, element), None, "nothing is left of an unloaded asset");

    let _loaded = world
        .resource::<AssetServer>()
        .load_from_bytes::<RenderTexture>(id, &bytes);
    frame(&mut world);
    assert!(held(&world, element) > first, "the asset draws again once it is loaded");

    world.resource::<AssetServer>().mark_missing(id);
    frame(&mut world);
    assert_eq!(
        held(&world, element),
        None,
        "nothing is left of an asset whose file is gone"
    );
}

/// A 4x2 image, `top` over `bottom`, encoded as a 24-bit BMP. Its rows are
/// stored bottom-up, in blue, green, red order, and 12 bytes need no padding.
fn bmp(top: [u8; 3], bottom: [u8; 3]) -> Vec<u8> {
    let pixels: Vec<u8> = [bottom, top]
        .iter()
        .flat_map(|[r, g, b]| [*b, *g, *r].repeat(4))
        .collect();
    let mut bytes = b"BM".to_vec();
    bytes.extend_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&[0; 4]);
    bytes.extend_from_slice(&54u32.to_le_bytes());
    bytes.extend_from_slice(&40u32.to_le_bytes());
    bytes.extend_from_slice(&4i32.to_le_bytes());
    bytes.extend_from_slice(&2i32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&24u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 24]);
    bytes.extend_from_slice(&pixels);
    bytes
}

/// An element handed a runtime texture draws the encoded image decoded into
/// it.
#[test]
fn an_element_shows_the_image_decoded_into_a_texture() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let image = acacia_image::decode_image(&bmp([255, 255, 0], [0, 255, 255])).expect("a BMP decodes");
    assert_eq!((image.width(), image.height()), (4, 2));
    let mut authored = gallery::authored("", "", false, SIZE);
    let mut registry = RuntimeTextureRegistry::new();
    let mut textures = TextureStore::new();
    let texture = registry
        .create(
            image.width(),
            image.height(),
            GpuTextureFormat::Rgba8UnormSrgb,
            gpu.limits(),
        )
        .expect("a texture with area is created");
    registry
        .set_pixels(texture, acacia_image::engine::texture_data(&image))
        .unwrap();
    registry
        .ensure_gpu_texture(texture, &gpu, &mut textures)
        .expect("the texture uploads");
    authored.insert_resource(registry);
    authored.insert_resource(textures);
    let (canvas, element) = image_element(&authored);
    set_element_image(
        &mut authored,
        canvas,
        element,
        UIImage::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(texture.value()))),
    )
    .unwrap();
    let (world, feature) = showing(&gpu, &mut authored, |_| {});
    let shown = render_prepared(&gpu, &world, feature.as_ref(), OUTPUT, CanvasMode::Overlay, [SIZE; 2]);
    // The 32px image stretches the image's two rows over [8, 24] and
    // [24, 40] down.
    assert_pixel(&shown, [24, 16], [255, 255, 0, 255], 1);
    assert_pixel(&shown, [24, 32], [0, 255, 255, 255], 1);
    assert_pixel(&shown, [4, 4], [0, 0, 0, 255], 1);
}
