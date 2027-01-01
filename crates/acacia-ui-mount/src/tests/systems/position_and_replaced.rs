#[test]
fn static_and_scrolled_dom_parents_do_not_trap_or_scroll_absolute_children() {
    let html = r#"
        <style>
            html, body { margin: 0; padding: 0; }
            #cb { position: relative; left: 20px; top: 30px; width: 300px; height: 200px; }
            #scroller { margin: 40px 0 0 10px; width: 100px; height: 80px; overflow: scroll; }
            #tall { width: 80px; height: 300px; }
            #abs { position: absolute; left: 5px; top: 6px; width: 20px; height: 15px; }
        </style>
        <body>
            <div id="cb">
                <div style="height: 10px"></div>
                <div id="scroller">
                    <div id="tall"></div>
                    <div id="abs"></div>
                </div>
            </div>
        </body>
    "#;
    let (mut world, entity) = input_canvas(html, 400, 400);
    let scroller = node_index(&world, entity, "#scroller");
    let abs = node_index(&world, entity, "#abs");

    let before = canvas(&world, entity).layout_rect(&world, abs).unwrap();
    assert!(
        (before.x() - 25.0).abs() < 0.5 && (before.y() - 36.0).abs() < 0.5,
        "abs must resolve against #cb (20+5, 30+6), got {before:?}"
    );

    let area = {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        crate::systems::scroll::area(state.scroll_view(&views), scroller).unwrap()
    };
    assert!(
        (area.content[1] - 300.0).abs() < 0.5,
        "abs hoisted to #cb must not alter #scroller extent: {area:?}"
    );

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(crate::systems::scroll::scroll_to(world, state, scroller, [0.0, 50.0]).is_some());
    });
    let after = canvas(&world, entity).layout_rect(&world, abs).unwrap();
    assert!(
        (after.x() - 25.0).abs() < 0.5 && (after.y() - 36.0).abs() < 0.5,
        "abs anchored to #cb outside #scroller must not move when #scroller scrolls: {after:?}"
    );
}

#[test]
fn fixed_pins_to_viewport_while_transformed_and_filtered_ancestors_capture_fixed() {
    let html = r#"
        <style>
            html, body { margin: 0; padding: 0; }
            #viewport-fixed { position: fixed; top: 10px; left: 12px; width: 40px; height: 20px; }
            #card { margin-top: 200px; width: 200px; height: 100px; transform: translateX(0px); }
            #card.plain { transform: none; }
            #trapped { position: fixed; top: 8px; left: 6px; width: 50%; height: 20px; }
            #fx { margin-top: 20px; width: 160px; height: 80px; backdrop-filter: blur(4px); }
            #fx-fixed { position: fixed; top: 4px; left: 5px; width: 50%; height: 16px; }
            #spacer { height: 2000px; }
        </style>
        <body>
            <div id="viewport-fixed"></div>
            <div id="card"><div id="trapped"></div></div>
            <div id="fx"><div id="fx-fixed"></div></div>
            <div id="spacer"></div>
        </body>
    "#;
    let (mut world, entity) = input_canvas(html, 400, 300);
    let root = canvas(&world, entity).root();
    let vfixed = node_index(&world, entity, "#viewport-fixed");
    let card = node_index(&world, entity, "#card");
    let trapped = node_index(&world, entity, "#trapped");
    let fx_fixed = node_index(&world, entity, "#fx-fixed");

    let vf0 = canvas(&world, entity).layout_rect(&world, vfixed).unwrap();
    let tr0 = canvas(&world, entity).layout_rect(&world, trapped).unwrap();
    let fx0 = canvas(&world, entity).layout_rect(&world, fx_fixed).unwrap();
    assert!((vf0.x() - 12.0).abs() < 0.5 && (vf0.y() - 10.0).abs() < 0.5);
    assert!((tr0.x() - 6.0).abs() < 0.5 && (tr0.y() - 208.0).abs() < 0.5 && (tr0.width() - 100.0).abs() < 0.5);
    assert!((fx0.x() - 5.0).abs() < 0.5 && (fx0.y() - 324.0).abs() < 0.5 && (fx0.width() - 80.0).abs() < 0.5);

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(crate::systems::scroll::scroll_to(world, state, root, [0.0, 150.0]).is_some());
    });
    let vf1 = canvas(&world, entity).layout_rect(&world, vfixed).unwrap();
    let tr1 = canvas(&world, entity).layout_rect(&world, trapped).unwrap();
    assert!(
        (vf1.y() - 10.0).abs() < 0.5,
        "viewport-fixed element must ignore root scroll: {vf1:?}"
    );
    assert!(
        (tr1.y() - 58.0).abs() < 0.5,
        "fixed inside transform container must move with its container: {tr1:?}"
    );

    // Toggling `transform` off re-homes `#trapped` back to the viewport ICB.
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.write_class_slot(world, card, "plain", true);
    });
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);

    let tr2 = canvas(&world, entity).layout_rect(&world, trapped).unwrap();
    assert!(
        (tr2.y() - 8.0).abs() < 0.5 && (tr2.width() - 200.0).abs() < 0.5,
        "removing transform should restore viewport CB for #trapped: {tr2:?}"
    );
}

#[test]
fn open_dialog_top_layer_sizes_percentages_against_viewport_inside_transformed_parent() {
    let html = r#"
        <style>
            html, body { margin: 0; padding: 0; }
            #host { position: relative; transform: translateX(10px); width: 100px; height: 80px; }
            dialog { width: 50%; height: 25%; margin: 0; padding: 0; border-width: 0; }
        </style>
        <body>
            <div id="host"><dialog id="dlg" open>Hi</dialog></div>
        </body>
    "#;
    let (mut world, entity) = input_canvas(html, 400, 200);
    crate::systems::popup::ui_popup_state_system(&mut world);
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    let dlg = node_index(&world, entity, "#dlg");
    let rect = canvas(&world, entity).layout_rect(&world, dlg).unwrap();
    assert!(
        (rect.width() - 200.0).abs() < 0.5 && (rect.height() - 50.0).abs() < 0.5,
        "top-layer dialog should resolve percentages against 400x200 viewport, got {rect:?}"
    );
}

#[test]
fn sticky_clamps_to_scrollport_and_containing_block_bounds() {
    let html = r#"
        <style>
            html, body { margin: 0; padding: 0; }
            #scroller { width: 200px; height: 100px; overflow: auto; }
            #section { height: 300px; padding-top: 20px; box-sizing: border-box; }
            #head { position: sticky; top: 10px; left: 15px; width: 40px; height: 30px; }
            #after { height: 400px; }
            #direct-scroller { margin-top: 20px; width: 200px; height: 100px; overflow: auto; }
            #direct-sticky { position: sticky; top: 5px; width: 50px; height: 20px; }
            #direct-tall { height: 400px; }
        </style>
        <body>
            <div id="scroller">
                <div id="section">
                    <div id="head"></div>
                </div>
                <div id="after"></div>
            </div>
            <div id="direct-scroller">
                <div style="height: 20px;"></div>
                <div id="direct-sticky"></div>
                <div id="direct-tall"></div>
            </div>
        </body>
    "#;
    let (mut world, entity) = input_canvas(html, 400, 400);
    let scroller = node_index(&world, entity, "#scroller");
    let head = node_index(&world, entity, "#head");
    let direct_scroller = node_index(&world, entity, "#direct-scroller");
    let direct_sticky = node_index(&world, entity, "#direct-sticky");

    let h0 = canvas(&world, entity).layout_rect(&world, head).unwrap();
    assert!((h0.y() - 20.0).abs() < 0.5, "before scroll, sticky sits at normal flow 20: {h0:?}");

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(crate::systems::scroll::scroll_to(world, state, scroller, [0.0, 100.0]).is_some());
    });
    let h1 = canvas(&world, entity).layout_rect(&world, head).unwrap();
    assert!(
        (h1.y() - 10.0).abs() < 0.5,
        "while scrolling inside section, sticky clamps to top 10px of scrollport: {h1:?}"
    );

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(crate::systems::scroll::scroll_to(world, state, scroller, [0.0, 280.0]).is_some());
    });
    let h2 = canvas(&world, entity).layout_rect(&world, head).unwrap();
    assert!(
        (h2.y() - (-10.0)).abs() < 0.5,
        "at section end (300 - 280 = 20, head height 30 -> y=-10), section CB stops sticky: {h2:?}"
    );

    // Direct child of scroll container (`CB == S`) uses full scrollable content extent.
    let ds0 = canvas(&world, entity).layout_rect(&world, direct_sticky).unwrap();
    assert!(
        (ds0.y() - 140.0).abs() < 0.5,
        "before scrolling direct-scroller, sticky sits at 120 + 20 = 140: {ds0:?}"
    );
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(crate::systems::scroll::scroll_to(world, state, direct_scroller, [0.0, 200.0]).is_some());
    });
    let ds1 = canvas(&world, entity).layout_rect(&world, direct_sticky).unwrap();
    assert!(
        (ds1.y() - 125.0).abs() < 0.5,
        "direct sticky child must stay stuck at scrollport top (120) + 5px throughout scroll: ds0={ds0:?} ds1={ds1:?}"
    );
}

#[test]
fn replaced_elements_report_intrinsic_sizes_aspect_ratio_and_relayout_on_load() {
    use acacia_core::{Asset, AssetId};
    use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat};
    use acacia_loader::{AssetServer, DevelopmentCatalog};
    use acacia_ui_core::{UIVectorImage, UIVectorImageLoader};
    use acacia_ui_paint::{ResolvedUIImage, UIImageMetrics, UIImageSource};

    let html = r#"
        <style>
            html, body { margin: 0; padding: 0; }
            #wrap { width: 300px; }
            #img-auto { display: block; }
            #img-w { display: block; width: 80px; }
            #img-h { display: block; height: 20px; }
            #img-max { display: block; max-width: 60px; }
            #svg-img { display: block; }
            #elem-img { display: block; }
            #ar-box { width: 120px; aspect-ratio: 4 / 3; }
            #inline-line { font-size: 16px; line-height: 20px; }
            #inline-svg { vertical-align: bottom; }
        </style>
        <body>
            <div id="wrap">
                <img id="img-auto" src="pic.png">
                <img id="img-w" src="pic.png">
                <img id="img-h" src="pic.png">
                <img id="img-max" src="pic.png">
                <img id="svg-img" src="icon.svg">
                <div id="elem-img"></div>
                <div id="ar-box"></div>
                <div id="inline-line">A <img id="inline-svg" src="icon.svg"> B</div>
            </div>
        </body>
    "#;
    let (mut world, entity) = input_canvas(html, 400, 600);

    let mut metrics = UIImageMetrics::default();
    let resolved = |size_px| ResolvedUIImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px,
    };
    metrics.replace_resolved(&std::collections::HashMap::from([(
        UIImageSource::Key("pic.png".into()),
        resolved([160.0, 80.0]),
    )]));
    world.insert_resource(metrics);

    let mut server = AssetServer::new();
    server.register_loader(UIVectorImageLoader);
    let svg_id = AssetId::new();
    let mut catalog = DevelopmentCatalog::new();
    catalog.register(svg_id, UIVectorImage::TYPE_NAME, "icon.svg", Some("icon.svg"));
    server.add_catalog(catalog);
    world.insert_resource(server);

    let mut targets = RuntimeRenderTextureRegistry::new();
    let rt_bits = targets
        .create(64, 32, TextureFormat::Rgba8UnormSrgb)
        .expect("render texture created")
        .value();
    world.insert_resource(targets);
    let elem_img_id = {
        let state = canvas(&world, entity);
        element(&world, &state, "#elem-img")
    };
    crate::element_image::set_element_image(
        &mut world,
        entity,
        elem_img_id,
        crate::element_image::UIImage::from(acacia_core::engine::texture_ref_from_parts(
            acacia_core::engine::TextureRefParts::RuntimeRenderTexture(rt_bits),
        )),
    )
    .unwrap();

    crate::systems::layout::ui_layout_system(&mut world);

    let state = canvas(&world, entity);
    let r_auto = state.layout_rect(&world, node_index(&world, entity, "#img-auto")).unwrap();
    let r_w = state.layout_rect(&world, node_index(&world, entity, "#img-w")).unwrap();
    let r_h = state.layout_rect(&world, node_index(&world, entity, "#img-h")).unwrap();
    let r_max = state.layout_rect(&world, node_index(&world, entity, "#img-max")).unwrap();
    let r_elem = state.layout_rect(&world, node_index(&world, entity, "#elem-img")).unwrap();
    let r_ar = state.layout_rect(&world, node_index(&world, entity, "#ar-box")).unwrap();
    let svg_node = node_index(&world, entity, "#svg-img");
    let r_svg_before = state.layout_rect(&world, svg_node).unwrap();
    drop(state);

    assert!((r_auto.width() - 160.0).abs() < 0.5 && (r_auto.height() - 80.0).abs() < 0.5, "{r_auto:?}");
    assert!((r_w.width() - 80.0).abs() < 0.5 && (r_w.height() - 40.0).abs() < 0.5, "{r_w:?}");
    assert!((r_h.width() - 40.0).abs() < 0.5 && (r_h.height() - 20.0).abs() < 0.5, "{r_h:?}");
    assert!((r_max.width() - 60.0).abs() < 0.5 && (r_max.height() - 30.0).abs() < 0.5, "{r_max:?}");
    assert!((r_elem.width() - 64.0).abs() < 0.5 && (r_elem.height() - 32.0).abs() < 0.5, "{r_elem:?}");
    assert!((r_ar.width() - 120.0).abs() < 0.5 && (r_ar.height() - 90.0).abs() < 0.5, "{r_ar:?}");
    assert!(r_svg_before.width().abs() < 0.5);

    // Load vector image bytes asynchronously and ensure layout updates automatically.
    let svg_bytes = UIVectorImage {
        size: [120.0, 40.0],
        shapes: Vec::new(),
    }
    .to_bytes()
    .unwrap();
    let _svg_handle = world
        .resource::<AssetServer>()
        .load_from_bytes::<UIVectorImage>(svg_id, &svg_bytes);
    crate::systems::layout::ui_layout_system(&mut world);

    let state = canvas(&world, entity);
    let r_svg_after = state.layout_rect(&world, svg_node).unwrap();
    let r_inline_svg = state.layout_rect(&world, node_index(&world, entity, "#inline-svg")).unwrap();
    assert!(
        (r_svg_after.width() - 120.0).abs() < 0.5 && (r_svg_after.height() - 40.0).abs() < 0.5,
        "vector image should resolve intrinsic size on load: {r_svg_after:?}"
    );
    assert!(
        (r_inline_svg.width() - 120.0).abs() < 0.5 && (r_inline_svg.height() - 40.0).abs() < 0.5,
        "inline vector image should resolve intrinsic size inside IFC: {r_inline_svg:?}"
    );
}

#[test]
fn video_poster_reports_intrinsic_size_and_updates_layout() {
    use acacia_api_desc::DescriptorKey;
    use acacia_ui_api::{UIAuthoringEntryKind, UIAuthoringFragment};
    use acacia_ui_paint::{ResolvedUIImage, UIImageMetrics, UIImageSource};

    let fragment = UIAuthoringFragment::new(DescriptorKey::new("acacia-video").unwrap(), 1)
        .package_entry(UIAuthoringEntryKind::Element, "video", "video_ui")
        .unwrap()
        .package_entry(UIAuthoringEntryKind::Attribute, "poster", "video_ui")
        .unwrap();
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[fragment]).unwrap();
    let doc = acacia_ui_compiler::compile_ui_document(
        "tests/video.html",
        r#"<!DOCTYPE html><html><head><style>
            html, body { margin: 0; padding: 0; }
            #vid { display: block; }
        </style></head><body><video id="vid" poster="poster.png"></video></body></html>"#,
        &manifest,
    )
    .unwrap();

    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 400,
        height: 300,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(acacia_window::WindowCommands::default());
    world.insert_resource(acacia_window::WindowInputFrames::default());
    world.insert_resource(UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(acacia_text::FontSystem::new());
    world.insert_resource(acacia_text::GlyphAtlas::new());
    let mut metrics = UIImageMetrics::default();
    metrics.replace_resolved(&std::collections::HashMap::from([(
        UIImageSource::Key("poster.png".into()),
        ResolvedUIImage {
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [96.0, 54.0],
        },
    )]));
    world.insert_resource(metrics);

    let entity = world.spawn();
    let state = crate::systems::canvas_sync::build_canvas_state_from_doc(
        &mut world,
        entity,
        &doc,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [400.0, 300.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    world.resource_mut::<UIDocumentStore>().insert(entity, state);
    crate::systems::ui_frame_context_system(&mut world);
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);

    let r_vid = canvas(&world, entity)
        .layout_rect(&world, node_index(&world, entity, "#vid"))
        .unwrap();
    assert!((r_vid.width() - 96.0).abs() < 0.5 && (r_vid.height() - 54.0).abs() < 0.5, "{r_vid:?}");
}

#[test]
fn canvas_uses_html_default_and_attribute_intrinsic_sizes_and_flows_inline() {
    let html = r#"
        <style>
            html, body { margin: 0; padding: 0; }
            #row { width: 500px; font-size: 16px; }
        </style>
        <body>
            <canvas id="default-c"></canvas>
            <canvas id="attr-c" width="120" height="60"></canvas>
            <canvas id="styled-c" width="200" height="100" style="width: 100px;"></canvas>
            <div id="row">
                <canvas id="c1" width="40" height="20"></canvas> <canvas id="c2" width="40" height="20"></canvas>
            </div>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 600, 600);
    let state = canvas(&world, entity);

    let default_idx = node_index(&world, entity, "#default-c");
    assert_eq!(state.style(&world, default_idx).display, Display::Inline);
    let r_def = state.layout_rect(&world, default_idx).unwrap();
    assert!(
        (r_def.width() - 300.0).abs() < 0.5 && (r_def.height() - 150.0).abs() < 0.5,
        "HTML §4.12.5 default canvas is 300x150: {r_def:?}"
    );

    let r_attr = state.layout_rect(&world, node_index(&world, entity, "#attr-c")).unwrap();
    assert!(
        (r_attr.width() - 120.0).abs() < 0.5 && (r_attr.height() - 60.0).abs() < 0.5,
        "canvas attributes set intrinsic size: {r_attr:?}"
    );

    let r_styled = state.layout_rect(&world, node_index(&world, entity, "#styled-c")).unwrap();
    assert!(
        (r_styled.width() - 100.0).abs() < 0.5 && (r_styled.height() - 50.0).abs() < 0.5,
        "canvas aspect ratio resolves auto height from width: {r_styled:?}"
    );

    let r_c1 = state.layout_rect(&world, node_index(&world, entity, "#c1")).unwrap();
    let r_c2 = state.layout_rect(&world, node_index(&world, entity, "#c2")).unwrap();
    assert!(
        (r_c1.y() - r_c2.y()).abs() < 0.5,
        "adjacent inline canvases share a line: c1={r_c1:?} c2={r_c2:?}"
    );
    assert!(
        r_c2.x() > r_c1.x() + r_c1.width(),
        "preserved space separates inline canvases: c1={r_c1:?} c2={r_c2:?}"
    );

    // Inline replaced canvas is classified as an atomic inline box in stacking.
    let c1_idx = node_index(&world, entity, "#c1");
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let plan = crate::systems::geometry::stacking::collect_stacking_context(
        crate::systems::geometry::stacking::StackingSources {
            tree: view,
            layout_tree: &state.layout_tree,
            inline_layout: &state.inline_layout,
            generated: Some(&state.generated),
        },
        state.root(),
        crate::systems::coordinates::ChildSpace::root(),
        true,
    )
    .expect("root stacking plan");
    let has_atomic_inline = plan.scope.inlines.iter().any(|entry| {
        matches!(
            entry,
            crate::systems::geometry::stacking::InlineEntry::AtomicInline(sub) if sub.root.idx == c1_idx
        )
    });
    assert!(
        has_atomic_inline,
        "inline replaced <canvas> must paint as an atomic inline box in Step 5"
    );
    assert!(crate::systems::layout::replaced::is_atomic_inline(view, default_idx));
}

#[test]
fn sticky_percentage_top_inset_resolves_against_scrollport_height() {
    let html = r#"
        <style>
            html, body { margin: 0; padding: 0; }
            #scroller { width: 200px; height: 200px; overflow: auto; }
            #sticky { position: sticky; top: 25%; width: 40px; height: 20px; }
            #tall { height: 500px; }
        </style>
        <body>
            <div id="scroller">
                <div style="height: 20px;"></div>
                <div id="sticky"></div>
                <div id="tall"></div>
            </div>
        </body>
    "#;
    let (mut world, entity) = input_canvas(html, 300, 300);
    let scroller = node_index(&world, entity, "#scroller");
    let sticky = node_index(&world, entity, "#sticky");
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(crate::systems::scroll::scroll_to(world, state, scroller, [0.0, 100.0]).is_some());
    });
    let rect = canvas(&world, entity).layout_rect(&world, sticky).unwrap();
    assert!((rect.y() - 50.0).abs() < 0.5, "25% of 200px scrollport is 50px: {rect:?}");
}
