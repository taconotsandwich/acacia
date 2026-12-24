//! Canvases drawn into a render texture, and render textures and runtime
//! textures shown in an element of a canvas.

use std::collections::HashMap;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_gpu::{
    GpuDevice, RenderTexture, RenderTextureRegistry, RuntimeTextureRegistry, TextureFormat as GpuTextureFormat,
    TextureStore,
};
use acacia_render::{CameraViewport, CameraViewportProviders};
use acacia_rhi::{Handle, TextureFormat};
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode};
use acacia_ui_mount::{
    UIDocumentStore, UIElementImage, set_element_image, ui_element_image_pump, ui_element_image_system,
};
use acacia_ui_paint::batch::{UIOverlayDrawList, UIScreenCameraDrawList, UIWorldSpaceDrawList};
use acacia_ui_paint::{UIDrawList, UIDynamicFramePumps};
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
    let mut targets = RenderTextureRegistry::new();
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
fn draw_into(gpu: &GpuDevice, world: &World, target: Handle<RenderTexture>, top: [u8; 4], bottom: [u8; 4]) {
    let color = world
        .resource::<RenderTextureRegistry>()
        .get(target)
        .and_then(|target| acacia_gpu::engine::RenderTextureState::of(target).color_texture)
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
    let mut targets = RenderTextureRegistry::new();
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
        Some(UIElementImage::RenderTexture(target.value())),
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
    assert!(registry.set_pixels(texture, acacia_image::engine::texture_data(&image)));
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
        Some(UIElementImage::Texture(texture.value())),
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
