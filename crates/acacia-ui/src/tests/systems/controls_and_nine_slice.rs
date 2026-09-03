#[test]
fn native_slider_click_on_track_sets_value() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [75.0, 5.0], &["LeftButton"]);
    let value: f32 = canvas(&world, entity)
        .value_at(s, "value")
        .expect("value written")
        .parse()
        .unwrap();
    assert!(
        (value - 0.75).abs() < 1e-3,
        "click at 75% of the track should set value ~0.75, got {value}"
    );
}

#[test]
fn native_slider_drag_clamps_to_range() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s" min="10" max="20"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    // Press inside the track at 50%...
    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    let mid: f32 = canvas(&world, entity)
        .value_at(s, "value")
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (mid - 15.0).abs() < 1e-3,
        "midpoint should be 15, got {mid}"
    );

    // ...then drag far past the right edge while held: value clamps to max.
    pointer_frame(&mut world, [500.0, 5.0], &["LeftButton"]);
    let clamped: f32 = canvas(&world, entity)
        .value_at(s, "value")
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (clamped - 20.0).abs() < 1e-3,
        "dragging past the end should clamp to max 20, got {clamped}"
    );
}

#[test]
fn native_slider_pointer_write_stays_finite_for_extreme_f32_endpoints() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s" min="-3.4e38" max="3.4e38"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let slider = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [25.0, 5.0], &["LeftButton"]);

    let value: f32 = canvas(&world, entity)
        .value_at(slider, "value")
        .expect("pointer interaction should write a slider value")
        .parse()
        .unwrap();
    assert!(
        value.is_finite(),
        "extreme finite endpoints must produce a finite value"
    );
    assert!(
        value < 0.0,
        "a quarter-track pointer should remain within the negative half"
    );
}

/// Focus a `0..100` slider by clicking the track centre (which seats the value
/// at 50), press `key`, and return the resulting canonical `value` attribute.
fn stepped_slider_value(key: &str) -> String {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s" min="0" max="100"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    key_frame(&mut world, [50.0, 5.0], &[key]);
    let value = canvas(&world, entity)
        .value_at(s, "value")
        .expect("stepping should write a value")
        .to_owned();
    value.to_string()
}

#[test]
fn native_slider_keys_step_the_value() {
    assert_eq!(stepped_slider_value("ArrowUp"), "51");
    assert_eq!(stepped_slider_value("ArrowRight"), "51");
    assert_eq!(stepped_slider_value("ArrowDown"), "49");
    assert_eq!(stepped_slider_value("ArrowLeft"), "49");
    assert_eq!(stepped_slider_value("PageUp"), "60");
    assert_eq!(stepped_slider_value("PageDown"), "40");
    assert_eq!(stepped_slider_value("Home"), "0");
    assert_eq!(stepped_slider_value("End"), "100");
}

#[test]
fn native_slider_click_focuses_and_click_elsewhere_blurs() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
#other { width: 40px; height: 10px; }
</style></head><body><slider id="s"></slider><panel id="other"></panel></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(s),
        "clicking the slider should focus it"
    );
    pointer_frame(&mut world, [50.0, 5.0], &[]);

    // A fresh press outside the slider blurs it.
    pointer_frame(&mut world, [120.0, 5.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        None,
        "clicking outside the slider should blur it"
    );
}

#[test]
fn native_slider_focus_does_not_request_window_text_input() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s"></slider></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);

    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    let requested = world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .any(|command| {
            matches!(
                command,
                acacia_window::WindowCommand::SetTextInputEnabled { enabled: true, .. }
            )
        });
    assert!(
        !requested,
        "focusing a slider must not request window text input"
    );
}

#[test]
fn native_text_input_focus_type_edit_and_blur() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
#other { width: 40px; height: 28px; }
</style></head><body><input id="f"></input><panel id="other"></panel></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 200);
    let f = node_index(&world, entity, "#f");

    // Click focuses the input.
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(f),
        "clicking the input should focus it"
    );

    // Typing inserts characters and advances the caret.
    type_frame(&mut world, [20.0, 14.0], "hi");
    assert_eq!(
        canvas(&world, entity).direct_text_content(f).as_deref(),
        Some("hi")
    );
    assert_eq!(canvas(&world, entity).caret, 2);

    // Backspace deletes before the caret.
    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    assert_eq!(
        canvas(&world, entity).direct_text_content(f).as_deref(),
        Some("h")
    );
    assert_eq!(canvas(&world, entity).caret, 1);

    // Home moves the caret to the start without changing text.
    key_frame(&mut world, [20.0, 14.0], &["Home"]);
    assert_eq!(canvas(&world, entity).caret, 0);
    assert_eq!(
        canvas(&world, entity).direct_text_content(f).as_deref(),
        Some("h")
    );

    // Clicking outside the input blurs it.
    pointer_frame(&mut world, [180.0, 14.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        None,
        "clicking outside the input should blur it"
    );
}

#[test]
fn focused_input_blurs_without_mutation_when_it_becomes_disabled() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
</style></head><body><input id="f">seed</input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 200);
    let input = node_index(&world, entity, "#f");
    let initial_text = canvas(&world, entity).direct_text_content(input);
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).focused_node, Some(input));

    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .set_value_at(input, "disabled", "true");
    type_frame(&mut world, [20.0, 14.0], "x");

    let state = canvas(&world, entity);
    assert_eq!(state.focused_node, None);
    assert_eq!(state.caret, 0);
    assert_eq!(state.direct_text_content(input), initial_text);
}

#[test]
fn native_focus_requests_window_text_input() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
</style></head><body><input id="f"></input></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 300, 200);

    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    let enabled = world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .any(|command| {
            matches!(
                command,
                acacia_window::WindowCommand::SetTextInputEnabled { enabled: true, .. }
            )
        });
    assert!(
        enabled,
        "focusing a text input should request window text input"
    );
}

#[test]
fn native_button_click_still_dispatches_click_event() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#b { width: 96px; height: 32px; }
</style></head><body><button id="b">Go</button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let b = node_index(&world, entity, "#b");

    pointer_frame(&mut world, [40.0, 16.0], &["LeftButton"]);
    pointer_frame(&mut world, [40.0, 16.0], &[]);
    let clicked = world
        .resource::<UiActionStream>()
        .iter()
        .any(|record| record.event.kind == UiActionKind::Click && record.node == b);
    assert!(
        clicked,
        "a native button click should publish a Click action"
    );
}

/// A remount is a new set of elements: the runtime state of the mount it
/// replaces is not carried onto them. (A reload whose content is identical is
/// not a remount at all -- it keeps the mount, and everything on it.)
#[test]
fn native_control_state_resets_on_document_reload() {
    let doc = crate::tests::document(TOGGLE_DOC);
    let mut state = build_canvas_state_from_doc(
        &doc,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
        },
    );

    // Simulate runtime interaction: the toggle is checked, an input focused.
    let t = state.dom().query_selector("#t").unwrap();
    state.set_value_at(t, "checked", "true");
    state.focused_node = Some(t);
    state.caret = 3;

    // Reloading from a document whose content differs remounts the canvas, and
    // the new mount starts from what the author wrote.
    let reloaded =
        crate::tests::document(&TOGGLE_DOC.replace("</body>", "<div id=\"added\"></div></body>"));
    replace_canvas_state_document(&mut state, &reloaded);
    let t = state.dom().query_selector("#t").unwrap();
    assert!(
        !state.is_checked(t),
        "reload should reset runtime checked state to authored"
    );
    assert_eq!(state.focused_node, None, "reload should clear focus");
    assert_eq!(state.caret, 0, "reload should reset the caret");
}

// -----------------------------------------------------------------------
// Nine-slice (`border-image`) geometry + source-UV finalization
// -----------------------------------------------------------------------

#[test]
fn ordinary_image_resolution_carries_full_uv_and_natural_size() {
    let image = acacia_image::Texture {
        width: 96,
        height: 48,
        format: acacia_image::ImageFormat::Rgba8,
        data: Vec::new(),
        mips: Vec::new(),
    };

    assert_eq!(
        ordinary_image_resolution(&image),
        ResolvedUiImage {
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [96.0, 48.0],
        }
    );
}

fn approx(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-4, "expected {b}, got {a}");
}

fn approx_pt(a: [f32; 2], b: [f32; 2]) {
    approx(a[0], b[0]);
    approx(a[1], b[1]);
}

/// A `BorderImage` with uniform pixel slices and `auto` widths (so the
/// destination edge widths equal the pixel slice values).
fn border_image_px(source: &str, slice_px: f32, fill: bool) -> acacia_ui_style::BorderImage {
    use acacia_ui_style::{BorderImageSliceValue, BorderImageWidthValue, Sides};
    acacia_ui_style::BorderImage {
        source: source.to_string(),
        slice: Sides::all(BorderImageSliceValue::Number(slice_px)),
        fill,
        width: Sides::all(BorderImageWidthValue::Auto),
    }
}

#[test]
fn build_nine_slice_emits_row_major_grid() {
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 10.0, true);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 1.0);

    assert_eq!(geo.key, "panel.png");
    // Pixel slices are carried verbatim into the source descriptor.
    assert_eq!(geo.source.slices, [10.0, 10.0, 10.0, 10.0]);
    assert_eq!(geo.source.percent, [false, false, false, false]);

    // Row-major destination rects for xs=[0,10,90,100], ys=[0,10,70,80].
    let q = &geo.quads;
    approx_pt(q[0].position, [0.0, 0.0]);
    approx_pt(q[0].size, [10.0, 10.0]);
    approx_pt(q[1].position, [10.0, 0.0]);
    approx_pt(q[1].size, [80.0, 10.0]);
    approx_pt(q[2].position, [90.0, 0.0]);
    approx_pt(q[2].size, [10.0, 10.0]);
    approx_pt(q[3].position, [0.0, 10.0]);
    approx_pt(q[3].size, [10.0, 60.0]);
    // center (fill = true) is painted
    approx_pt(q[4].position, [10.0, 10.0]);
    approx_pt(q[4].size, [80.0, 60.0]);
    approx_pt(q[5].position, [90.0, 10.0]);
    approx_pt(q[5].size, [10.0, 60.0]);
    approx_pt(q[6].position, [0.0, 70.0]);
    approx_pt(q[6].size, [10.0, 10.0]);
    approx_pt(q[7].position, [10.0, 70.0]);
    approx_pt(q[7].size, [80.0, 10.0]);
    approx_pt(q[8].position, [90.0, 70.0]);
    approx_pt(q[8].size, [10.0, 10.0]);
}

#[test]
fn build_nine_slice_omits_center_without_fill() {
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 10.0, false);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 1.0);

    // Center still positioned, but zero-sized so it draws nothing.
    approx_pt(geo.quads[4].position, [10.0, 10.0]);
    approx_pt(geo.quads[4].size, [0.0, 0.0]);
    // Edges/corners unaffected by the missing fill.
    approx_pt(geo.quads[1].size, [80.0, 10.0]);
    approx_pt(geo.quads[3].size, [10.0, 60.0]);
}

#[test]
fn build_nine_slice_shrinks_overlapping_edges() {
    // 10x10 element with 8px slices per side: opposite edges (8 + 8 = 16)
    // exceed the 10px extent, so each is scaled by 10/16 = 0.625 -> 5px.
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 8.0, true);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 10.0, 10.0, 1.0);

    // Corners shrink to 5x5; the middle band collapses to zero.
    approx_pt(geo.quads[0].size, [5.0, 5.0]);
    approx_pt(geo.quads[8].size, [5.0, 5.0]);
    // Top-center: middle column width = xs[2]-xs[1] = 5-5 = 0.
    approx(geo.quads[1].size[0], 0.0);
    approx(geo.quads[1].size[1], 5.0);
    // Bottom-right corner starts at (5, 5).
    approx_pt(geo.quads[8].position, [5.0, 5.0]);
    // Source descriptor is unchanged by destination reduction.
    assert_eq!(geo.source.slices, [8.0, 8.0, 8.0, 8.0]);
}

#[test]
fn build_nine_slice_corner_sizes_are_resize_invariant() {
    // Corner destination sizes depend only on the (pixel) slice widths, not on
    // the element size -- the whole point of nine-slice. Resizing the element
    // must leave the four corner quads identical.
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 12.0, true);
    let small = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 1.0);
    let large = build_nine_slice(&bi, &style, 0.0, 0.0, 240.0, 160.0, 1.0);

    for &corner in &[0usize, 2, 6, 8] {
        approx_pt(small.quads[corner].size, [12.0, 12.0]);
        approx_pt(large.quads[corner].size, [12.0, 12.0]);
    }
    // Edges do stretch with the element.
    approx(small.quads[1].size[0], 76.0); // 100 - 12 - 12
    approx(large.quads[1].size[0], 216.0); // 240 - 12 - 12
}

#[test]
fn build_nine_slice_propagates_opacity_to_quads() {
    let style = acacia_ui_style::ComputedStyle::default();
    let bi = border_image_px("panel.png", 10.0, true);
    let geo = build_nine_slice(&bi, &style, 0.0, 0.0, 100.0, 80.0, 0.5);
    for q in &geo.quads {
        approx(q.color[3], 0.5);
    }
}

#[test]
fn nine_slice_instance_uvs_maps_full_texture() {
    let resolved = ResolvedUiImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [100.0, 100.0],
    };
    let source = acacia_ui_paint::NineSliceSource {
        slices: [10.0, 10.0, 10.0, 10.0],
        percent: [false, false, false, false],
    };
    let uvs = nine_slice_instance_uvs(resolved, &source);

    // Fractions 0.1 -> boundaries [0, 0.1, 0.9, 1].
    approx_pt(uvs[0].0, [0.0, 0.0]);
    approx_pt(uvs[0].1, [0.1, 0.1]);
    approx_pt(uvs[1].0, [0.1, 0.0]);
    approx_pt(uvs[1].1, [0.9, 0.1]);
    approx_pt(uvs[2].0, [0.9, 0.0]);
    approx_pt(uvs[2].1, [1.0, 0.1]);
    approx_pt(uvs[4].0, [0.1, 0.1]);
    approx_pt(uvs[4].1, [0.9, 0.9]);
    approx_pt(uvs[8].0, [0.9, 0.9]);
    approx_pt(uvs[8].1, [1.0, 1.0]);
}

#[test]
fn nine_slice_instance_uvs_maps_into_atlas_subrect() {
    // A 64x64 sprite packed into a quarter of the atlas; 16px slices -> 0.25.
    let resolved = ResolvedUiImage {
        uv_min: [0.25, 0.5],
        uv_max: [0.5, 0.75],
        size_px: [64.0, 64.0],
    };
    let source = acacia_ui_paint::NineSliceSource {
        slices: [16.0, 16.0, 16.0, 16.0],
        percent: [false, false, false, false],
    };
    let uvs = nine_slice_instance_uvs(resolved, &source);

    // ax(t) = 0.25 + 0.25*t, ay(t) = 0.5 + 0.25*t; boundaries at t in {0,.25,.75,1}.
    approx_pt(uvs[0].0, [0.25, 0.5]);
    approx_pt(uvs[0].1, [0.3125, 0.5625]);
    approx_pt(uvs[8].0, [0.4375, 0.6875]);
    approx_pt(uvs[8].1, [0.5, 0.75]);
    // Never escapes the atlas sub-rect.
    for (uv_min, uv_max) in &uvs {
        assert!(uv_min[0] >= 0.25 - 1e-4 && uv_max[0] <= 0.5 + 1e-4);
        assert!(uv_min[1] >= 0.5 - 1e-4 && uv_max[1] <= 0.75 + 1e-4);
    }
}

#[test]
fn nine_slice_instance_uvs_percent_is_size_independent() {
    // Percentage slices do not need the source pixel size: `size_px` is unknown
    // (zero) here yet the fractions still resolve to 25%.
    let resolved = ResolvedUiImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [0.0, 0.0],
    };
    let source = acacia_ui_paint::NineSliceSource {
        slices: [25.0, 25.0, 25.0, 25.0],
        percent: [true, true, true, true],
    };
    let uvs = nine_slice_instance_uvs(resolved, &source);
    approx_pt(uvs[0].0, [0.0, 0.0]);
    approx_pt(uvs[0].1, [0.25, 0.25]);
    approx_pt(uvs[4].0, [0.25, 0.25]);
    approx_pt(uvs[4].1, [0.75, 0.75]);
}

#[test]
fn nine_slice_instance_uvs_shrinks_overlapping_source_insets() {
    // 60px slices on a 100px-wide source -> 0.6 each; opposite pair sums to 1.2
    // and is scaled to 0.5 each, collapsing the middle source column.
    let resolved = ResolvedUiImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [100.0, 100.0],
    };
    let source = acacia_ui_paint::NineSliceSource {
        slices: [60.0, 60.0, 60.0, 60.0],
        percent: [false, false, false, false],
    };
    let uvs = nine_slice_instance_uvs(resolved, &source);
    // Left column ends at 0.5, right column begins at 0.5: zero-width middle.
    approx(uvs[0].1[0], 0.5);
    approx(uvs[1].0[0], 0.5);
    approx(uvs[1].1[0], 0.5);
    approx(uvs[2].0[0], 0.5);
}
