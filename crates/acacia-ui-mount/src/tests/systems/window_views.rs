use crate::engine::UICanvasDocumentHandle;

#[test]
fn each_window_rasterizes_its_own_glyphs_for_its_own_display() {
    let mut world = two_display_world();
    let on_primary = mount_text_canvas(&mut world, PRIMARY_WINDOW_ID);
    let on_second = mount_text_canvas(&mut world, SECOND_WINDOW);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);

    assert_eq!(canvas(&world, on_primary).atlas_scale, 1.0);
    assert_eq!(
        canvas(&world, on_second).atlas_scale,
        2.0,
        "a canvas on a 2x window rasterizes at 2x, whatever display the first window is on"
    );

    let text = scaled_text_node(&world, on_second);
    let glyphs = shaped_glyphs(&world, on_second, text);
    assert!(
        !glyphs.is_empty(),
        "the fixture must shape glyphs for this test to mean anything"
    );
    for (index, glyph) in glyphs.iter().enumerate() {
        assert!(
            atlas_region(&world, glyph, 2.0).is_some(),
            "glyph {index} of the second window needs a bitmap at that window's physical size"
        );
    }

    // Authored layout is logical, so the two canvases lay out the same text the
    // same way however far apart their displays are.
    let primary_text = scaled_text_node(&world, on_primary);
    assert_eq!(
        shaped_glyphs(&world, on_primary, primary_text)
            .iter()
            .map(|glyph| glyph.advance_width)
            .collect::<Vec<_>>(),
        glyphs
            .iter()
            .map(|glyph| glyph.advance_width)
            .collect::<Vec<_>>(),
        "display scale reaches the atlas and the paint, never the authored layout"
    );
}

fn multi_window_responsive_doc() -> &'static str {
    r#"<!doctype html>
<html>
  <head>
    <style>
      html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
      #panel { width: 50vw; height: 25vh; }
      #adaptive { width: 40px; height: 20px; }
      @media (min-width: 900px) and (min-resolution: 1.5dppx) {
        #adaptive { width: 160px; height: 48px; }
      }
    </style>
  </head>
  <body>
    <div id="panel"></div>
    <div id="adaptive">Hello</div>
  </body>
</html>"#
}

#[test]
fn asymmetric_windows_lay_out_and_resolve_media_queries_independently() {
    let mut world = two_display_world();
    let doc = crate::test_support::document(multi_window_responsive_doc());
    let mut mount_scaled = |window| {
        let entity = world.spawn();
        let state = build_canvas_state_from_doc(
            &mut world,
            entity,
            &doc,
            None,
            UICanvasBuildConfig {
                mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: window,
                sort_layer: SortLayer::new(1),
                sort_order: SortOrder::new(0),
                target_camera: None,
                world_placement: None,
                reference_resolution: [1000.0, 500.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
                clock: acacia_core::ClockId::REAL,
            },
        );
        world.resource_mut::<UIDocumentStore>().insert(entity, state);
        entity
    };
    let on_primary = mount_scaled(PRIMARY_WINDOW_ID);
    let on_second = mount_scaled(SECOND_WINDOW);

    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);

    // Primary: 800x600 @ 1x vs 1000x500 ref (match=0.5) => scale = sqrt(0.8 * 1.2)
    // Secondary: 2560x1440 @ 2x => 1280x720 logical vs 1000x500 ref (match=0.5) => scale = sqrt(1.28 * 1.44)
    let primary_scale = (0.8_f32 * 1.2_f32).sqrt();
    let second_scale = (1.28_f32 * 1.44_f32).sqrt();
    let primary_size = [800.0 / primary_scale, 600.0 / primary_scale];
    let second_size = [1280.0 / second_scale, 720.0 / second_scale];

    let primary_panel = node_layout(&world, on_primary, node_index(&world, on_primary, "#panel"));
    let second_panel = node_layout(&world, on_second, node_index(&world, on_second, "#panel"));
    assert!((primary_panel.width() - (primary_size[0] * 0.5)).abs() < 0.05);
    assert!((primary_panel.height() - (primary_size[1] * 0.25)).abs() < 0.05);
    assert!((second_panel.width() - (second_size[0] * 0.5)).abs() < 0.05);
    assert!((second_panel.height() - (second_size[1] * 0.25)).abs() < 0.05);

    // Media queries evaluate per canvas's own window viewport and resolution.
    let primary_adaptive = node_layout(&world, on_primary, node_index(&world, on_primary, "#adaptive"));
    let second_adaptive = node_layout(&world, on_second, node_index(&world, on_second, "#adaptive"));
    assert!((primary_adaptive.width() - 40.0).abs() < 0.05);
    assert!((second_adaptive.width() - 160.0).abs() < 0.05);
    assert_ne!(canvas(&world, on_primary).atlas_scale, canvas(&world, on_second).atlas_scale);
}

#[test]
fn retargeting_a_live_canvas_between_windows_updates_scale_layout_and_styles() {
    let mut world = two_display_world();
    crate::canvas::register_canvas_components(&mut world);
    let doc = crate::test_support::document(multi_window_responsive_doc());
    let doc_id = acacia_core::AssetId::new();
    let mut assets = crate::UIDocumentAssets::new();
    assets.insert(doc_id, doc);
    world.insert_resource(assets);
    let handle = acacia_loader::Handle::new(doc_id);
    let entity = world.spawn();
    world.add_component(
        entity,
        crate::canvas::UICanvas {
            document_id: handle,
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            frame_mode: crate::canvas::CanvasFrameMode::Window,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [800.0, 600.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            integer_scale: false,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: None,
        },
    );

    let settle_all = |world: &mut World| {
        ui_canvas_sync_system(world);
        ui_frame_context_system(world);
        ui_style_resolution_system(world);
        ui_layout_system(world);
        ui_text_shaping_system(world);
    };

    settle_all(&mut world);
    assert_eq!(canvas(&world, entity).target_window, PRIMARY_WINDOW_ID);
    assert_eq!(canvas(&world, entity).atlas_scale, 1.0);
    assert!((node_layout(&world, entity, node_index(&world, entity, "#panel")).width() - 400.0).abs() < 0.1);
    assert!((node_layout(&world, entity, node_index(&world, entity, "#adaptive")).width() - 40.0).abs() < 0.1);

    // Move live canvas from 800x600@1x primary to 2560x1440@2x (1280x720 logical) secondary window.
    world
        .get_component_mut::<crate::canvas::UICanvas>(entity)
        .unwrap()
        .target_window = SECOND_WINDOW;
    settle_all(&mut world);
    assert_eq!(canvas(&world, entity).target_window, SECOND_WINDOW);
    assert_eq!(canvas(&world, entity).atlas_scale, 2.0);
    assert!((node_layout(&world, entity, node_index(&world, entity, "#panel")).width() - 640.0).abs() < 0.1);
    assert!((node_layout(&world, entity, node_index(&world, entity, "#adaptive")).width() - 160.0).abs() < 0.1);

    // Move back to primary and confirm reversal.
    world
        .get_component_mut::<crate::canvas::UICanvas>(entity)
        .unwrap()
        .target_window = PRIMARY_WINDOW_ID;
    settle_all(&mut world);
    assert_eq!(canvas(&world, entity).target_window, PRIMARY_WINDOW_ID);
    assert_eq!(canvas(&world, entity).atlas_scale, 1.0);
    assert!((node_layout(&world, entity, node_index(&world, entity, "#panel")).width() - 400.0).abs() < 0.1);
    assert!((node_layout(&world, entity, node_index(&world, entity, "#adaptive")).width() - 40.0).abs() < 0.1);
}

#[test]
fn a_window_measures_a_css_pixel_against_the_density_of_its_monitor() {
    let mut world = World::new();
    let mut scales = HashMap::new();
    world.insert_resource(WindowState {
        scale_factor: 2.0,
        pixels_per_inch: Some(384.0),
        ..WindowState::default()
    });
    window_physical_size_scales_into(&world, &mut scales);
    assert_eq!(
        scales.get(&PRIMARY_WINDOW_ID),
        Some(&2.0),
        "384 pixels to the inch at scale 2 is two logical pixels for every CSS pixel"
    );

    world.insert_resource(WindowState {
        scale_factor: 2.0,
        pixels_per_inch: None,
        ..WindowState::default()
    });
    window_physical_size_scales_into(&world, &mut scales);
    assert_eq!(
        scales.get(&PRIMARY_WINDOW_ID),
        Some(&1.0),
        "a monitor that reports no density keeps one logical pixel per CSS pixel"
    );
}

#[test]
fn camera_frame_on_secondary_window_covers_full_window() {
    use acacia_render::{CameraSourceKind, CameraViewport, CameraViewportProviders};
    use crate::systems::layout::canvas_screen_rect;
    use crate::systems::window_hit::{UICanvasTarget, hit_test_window};

    struct BarCamera(acacia_core::Entity);
    impl acacia_ecs::Resource for BarCamera {}

    fn provide_viewports(world: &World, viewports: &mut HashMap<acacia_core::Entity, CameraViewport>) {
        if let Some(cam) = world.get_resource::<BarCamera>() {
            viewports.insert(
                cam.0,
                CameraViewport {
                    x: 0.1,
                    y: 0.0,
                    width: 0.8,
                    height: 1.0,
                },
            );
        }
    }

    fn provide_main_camera(world: &World) -> Option<(acacia_core::Entity, i32)> {
        Some((world.get_resource::<BarCamera>()?.0, 0))
    }

    let corner_doc_markup = r#"<!doctype html>
<html>
  <head>
    <style>
      html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
      #corner-btn { position: absolute; left: 0; top: 0; width: 20px; height: 20px; }
    </style>
  </head>
  <body><div id="corner-btn"></div></body>
</html>"#;

    let mut world = two_display_world();
    crate::canvas::register_canvas_components(&mut world);
    let cam = world.spawn();
    world.insert_resource(BarCamera(cam));
    let mut providers = CameraViewportProviders::new();
    providers.register_viewport_provider(provide_viewports);
    providers.register_window_main_camera_provider(CameraSourceKind::Camera2D, provide_main_camera);
    world.insert_resource(providers);

    let doc = crate::test_support::document(corner_doc_markup);
    let doc_id = acacia_core::AssetId::new();
    let mut assets = crate::UIDocumentAssets::new();
    assets.insert(doc_id, doc);
    world.insert_resource(assets);
    let handle = acacia_loader::Handle::new(doc_id);

    let make_canvas = |window: WindowId, target_camera: Option<acacia_render::CameraRef>| {
        crate::canvas::UICanvas::default()
            .with_document_id_handle(handle.clone())
            .with_mode(crate::canvas::RenderMode::ScreenSpaceOverlay)
            .with_frame_mode(crate::canvas::CanvasFrameMode::CameraFrame)
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_target_window(window)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_target_camera(target_camera)
    };

    let on_primary = world.spawn();
    let on_second = world.spawn();
    world.add_component(on_primary, make_canvas(PRIMARY_WINDOW_ID, None));
    world.add_component(on_second, make_canvas(SECOND_WINDOW, None));

    let settle = |world: &mut World| {
        ui_canvas_sync_system(world);
        ui_frame_context_system(world);
        ui_style_resolution_system(world);
        ui_layout_system(world);
    };

    let cases = [
        ("unset target_camera", None),
        (
            "explicit target_camera",
            Some(acacia_render::engine::camera_ref_from_entity_unchecked(cam)),
        ),
    ];

    for (label, target_camera) in cases {
        world
            .get_component_mut::<crate::canvas::UICanvas>(on_primary)
            .unwrap()
            .set_target_camera(target_camera);
        world
            .get_component_mut::<crate::canvas::UICanvas>(on_second)
            .unwrap()
            .set_target_camera(target_camera);
        settle(&mut world);

        let store = world.resource::<UIDocumentStore>();
        let ctx = world.resource::<UIFrameContext>();
        let primary_state = store.get(on_primary).unwrap();
        let second_state = store.get(on_second).unwrap();

        // First window (800x600 @ 1x) is framed inside the camera's [0.1..0.9] area.
        assert_eq!(
            canvas_screen_rect(primary_state, &ctx),
            Some([80, 0, 640, 600]),
            "{label}: primary window canvas must be framed inside the camera viewport"
        );
        assert_eq!(
            primary_state.last_layout_size,
            Some([640.0, 600.0]),
            "{label}: primary window canvas must lay out at the framed area"
        );
        let primary_btn = node_index(&world, on_primary, "#corner-btn");
        assert!(
            hit_test_window(&world, &store, PRIMARY_WINDOW_ID, [5.0, 5.0]).is_none(),
            "{label}: bar click on primary window must miss the framed canvas"
        );
        let primary_hit = hit_test_window(&world, &store, PRIMARY_WINDOW_ID, [85.0, 5.0])
            .expect("framed corner click on primary window must hit");
        assert_eq!(
            (primary_hit.canvas, &primary_hit.target),
            (on_primary, &UICanvasTarget::Element(primary_btn))
        );

        // Second window (2560x1440 @ 2x -> 1280x720 logical) draws no camera, so it covers
        // the full second window without taking the primary window's bars.
        assert_eq!(
            canvas_screen_rect(second_state, &ctx),
            None,
            "{label}: secondary window canvas must draw full window (canvas_screen_rect == None)"
        );
        assert_eq!(
            second_state.last_layout_size,
            Some([1280.0, 720.0]),
            "{label}: secondary window canvas must lay out on the full second window"
        );
        let second_btn = node_index(&world, on_second, "#corner-btn");
        let second_hit = hit_test_window(&world, &store, SECOND_WINDOW, [5.0, 5.0])
            .unwrap_or_else(|| panic!("{label}: corner click on secondary window must hit full-window canvas"));
        assert_eq!(
            (second_hit.canvas, &second_hit.target),
            (on_second, &UICanvasTarget::Element(second_btn))
        );
    }
}
