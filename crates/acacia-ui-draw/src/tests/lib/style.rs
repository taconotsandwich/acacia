#[test]
fn text_align_offsets_lines_inside_layout_width() {
    assert_eq!(line_text_offset_x(TextAlign::Left, 100.0, 40.0), 0.0);
    assert_eq!(line_text_offset_x(TextAlign::Center, 100.0, 40.0), 30.0);
    assert_eq!(line_text_offset_x(TextAlign::Right, 100.0, 40.0), 60.0);
}

// -----------------------------------------------------------------------
// External stylesheet loading
// -----------------------------------------------------------------------

#[test]
fn runtime_style_transition_repaints_nested_absolute_panel() {
    let doc = acacia_ui_mount::test_support::document(
        r##"
            <html>
              <head>
                <style>
                  html, body, #title-screen, #game-screen, #howto { display: flex; }
                  html, body {
                    width: 100%;
                    height: 100%;
                    margin: 0;
                    padding: 0;
                  }
                  body {
                    flex-direction: column;
                  }
                  #title-screen {
                    width: 100%;
                    height: 100%;
                    position: relative;
                    left: 0px;
                    top: 0px;
                    background-color: #ff0000;
                  }
                  #game-screen {
                    width: 100%;
                    height: 100%;
                    position: absolute;
                    left: -2000px;
                    top: 0px;
                    flex-direction: column;
                  }
                  #howto {
                    width: 100px;
                    height: 50px;
                    position: absolute;
                    left: -2000px;
                    top: 10px;
                    background-color: transparent;
                    background-image: url("project://assets/ui/chrome/instructions.png");
                    color: #373737;
                  }
                  #title-screen.hidden {
                    left: -2000px;
                    opacity: 0;
                  }
                  #game-screen.shown {
                    left: 0px;
                  }
                  #howto.shown {
                    left: 253px;
                    top: 160px;
                  }
                </style>
              </head>
              <body>
                <div id="title-screen"></div>
                <div id="game-screen">
                  <div id="howto">How to play</div>
                </div>
              </body>
            </html>
            "##,
    );
    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 2560,
        height: 1440,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    world.insert_resource(UIScreenCameraDrawList::new());
    world.insert_resource(UIWorldSpaceDrawList::new());
    let entity = world.spawn();
    let mut state = build_canvas_state_from_doc(
        &mut world,
        entity,
        &doc,
        None,
        UICanvasBuildConfig {
            mode: acacia_ui_mount::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ScaleWithScreenSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [1344.0, 768.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    let title = state.query_selector(&world, "#title-screen").expect("title screen");
    let game = state.query_selector(&world, "#game-screen").expect("game screen");
    let howto = state.query_selector(&world, "#howto").expect("howto");

    assert!(state.write_class_slot(&mut world, title, "hidden", true));
    assert!(state.write_class_slot(&mut world, game, "shown", true));
    assert!(state.write_class_slot(&mut world, howto, "shown", true));
    world
        .resource_mut::<UIDocumentStore>()
        .insert(entity, state);

    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);

    let draw_list = world.resource::<UIDrawList>();
    assert!(
        draw_list.image_instances.iter().any(|image| {
                image.instance.position == [253.0, 160.0]
                    && image.instance.size == [100.0, 50.0]
                    && image.instance.color[3] > 0.9
            }),
            "runtime style writes should repaint visible nested image-backed how-to panel, images: {:?}",
            draw_list.image_instances
        );
    assert!(
        draw_list
            .text_instances
            .iter()
            .any(|text| text.position[0] >= 253.0 && text.position[1] >= 160.0),
        "runtime style writes should repaint nested how-to text, text: {:?}",
        draw_list.text_instances
    );
}
