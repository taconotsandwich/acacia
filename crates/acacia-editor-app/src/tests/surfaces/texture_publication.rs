use acacia_app::{SortLayer, SortOrder};
use acacia_core::Vector2;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::viewport_contract::PublishedSurface;
use acacia_gpu::{MAX_TEXTURE_EXCHANGE_SLOTS, TextureExchangeDescriptor, texture_exchange};
use acacia_loader::Handle;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rhi::{BufferDataLayout, Extent3d, Origin3d, TextureAspect, TextureFormat, TextureUsages};
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_ui_mount::{UICanvas, UIDocumentStore};
use acacia_ui_paint::{UIDynamicFramePumps, UIDynamicImageSources, UIDynamicSourceFormat};
use acacia_window::PRIMARY_WINDOW_ID;

use super::super::pump;
use super::{SurfaceFrames, SurfaceKind};

use crate::test_driver as driver;

#[test]
fn the_first_game_texture_replaces_the_edit_preview_without_a_tab_switch() {
    replace_preview(1);
}

#[test]
fn the_first_game_texture_replaces_the_edit_preview_without_a_tab_switch_after_coalescing() {
    replace_preview(MAX_TEXTURE_EXCHANGE_SLOTS as u64);
}

fn replace_preview(generation: u64) {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(16, 16);
    if !renderer.gpu_ready() {
        return;
    }
    renderer
        .apply_authored_renderer(&acacia_loader::RendererManifest::default())
        .unwrap();
    let document = Handle::new(acacia_core::AssetId::NIL);
    assert!(acacia_loader::engine::handle_set_loading(&document));
    assert!(acacia_loader::engine::handle_set_loaded(
        &document,
        driver::load_document(
            "<!DOCTYPE html><html><head><style>html,body { margin:0; width:100%; height:100%; } \
         img { display:block; width:100%; height:100%; }</style></head><body><img id=\"game\"></body></html>"
        )
    ));
    let world = &mut renderer.app_mut().world;
    let canvas = world.spawn();
    world.add_component(
        canvas,
        UICanvas::default()
            .with_document_id_handle(document)
            .with_mode(acacia_ui_mount::RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(acacia_ui_mount::CanvasScaleMode::ConstantPixelSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::new(16.0, 16.0))
            .with_screen_match_mode(acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );
    renderer
        .capture_frame(ViewportSurfaceKind::RuntimeGameView, std::time::Duration::from_secs(5))
        .unwrap();
    let world = &mut renderer.app_mut().world;
    let source = world
        .resource_scope::<UIDocumentStore, _>(|world, mut store| {
            let document = store.get_mut(canvas).unwrap();
            let element = document.element_handle(world, "game").unwrap();
            let source = acacia_ui_paint::UIDynamicSourceId::new(PRIMARY_WINDOW_ID, element);
            let entity = document.resolve(world, element).unwrap();
            document.set_dynamic_image_slot(world, entity, Some(source));
            source
        })
        .unwrap();
    world
        .resource_mut::<UIDynamicImageSources>()
        .register(source, UIDynamicSourceFormat::Texture);
    world.resource_mut::<UIDynamicFramePumps>().register(pump);
    world.insert_resource(SurfaceFrames::default());
    world
        .resource_mut::<SurfaceFrames>()
        .active
        .push((SurfaceKind::GameView, source));
    let gpu = world.resource::<acacia_gpu::GpuDevice>().clone();
    let mut offered = 0;
    for color in [[0, 0, 0, 255], [255, 0, 0, 255]] {
        // Edit preview and Play's shared slots have independent exchanges.
        // Both can reach the same generation before the UI takes the latest
        // publication, including when session frames coalesce between updates.
        let (mut producer, consumer) = texture_exchange(
            &gpu,
            TextureExchangeDescriptor {
                label: "first game texture",
                format: TextureFormat::Rgba8UnormSrgb,
                usage: TextureUsages::COPY_DST | TextureUsages::COPY_SRC,
                slots: MAX_TEXTURE_EXCHANGE_SLOTS,
            },
        );
        for _ in 0..generation {
            publish(&gpu, &mut producer, color);
        }
        assert_eq!(consumer.latest().unwrap().generation, generation);
        renderer.app_mut().world.resource_mut::<SurfaceFrames>().show(
            SurfaceKind::GameView,
            None,
            PublishedSurface {
                kind: ViewportSurfaceKind::RuntimeGameView,
                width: 16,
                height: 16,
                overlay: None,
            },
            consumer,
        );
        offered += 1;
        let pixels = renderer
            .capture_frame(ViewportSurfaceKind::RuntimeGameView, std::time::Duration::from_secs(5))
            .unwrap();
        assert_eq!(
            &pixels[(8 * 16 + 8) * 4..][..4],
            &color,
            "the UI still shows the previous texture after publication {offered}"
        );
        if offered == 2 {
            // The exchange can advance between the host update and paint.
            // Its next frame must also show without a new receive or tab.
            let blue = [0, 0, 255, 255];
            publish(&gpu, &mut producer, blue);
            let pixels = renderer
                .capture_frame(ViewportSurfaceKind::RuntimeGameView, std::time::Duration::from_secs(5))
                .unwrap();
            assert_eq!(&pixels[(8 * 16 + 8) * 4..][..4], &blue);
        }
    }
    assert_eq!(offered, 2, "one edit frame and one game frame, with no tab switch");
}

fn publish(gpu: &acacia_gpu::GpuDevice, producer: &mut acacia_gpu::TextureProducer, color: [u8; 4]) {
    let slot = producer.acquire(16, 16).unwrap().unwrap();
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: slot.texture(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &color.repeat(16 * 16),
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(16 * 4),
            rows_per_image: Some(16),
        },
        Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    producer.publish(slot);
}
