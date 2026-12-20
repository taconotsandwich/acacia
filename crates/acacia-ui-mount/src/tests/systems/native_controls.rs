

#[test]
fn visibility_hidden_element_is_not_hit_testable() {
    let base = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#a { width: 100px; height: 100px; __VIS__ }
</style></head><body><div id="a"></div></body></html>"#;

    // Visible: a point over #a hits #a.
    let visible = base.replace("__VIS__", "");
    let (world, entity) = input_canvas(&visible, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visible element should be hit"
    );

    // Hidden: the same point no longer hits #a; it falls through to an
    // ancestor, matching CSS `visibility: hidden` non-interactivity.
    let hidden = base.replace("__VIS__", "visibility: hidden;");
    let (world, entity) = input_canvas(&hidden, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_ne!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visibility:hidden element must not be hit"
    );
}

/// A `summary` its `details` owns draws a marker in the colour `::marker`
/// gives it, left of its content, pointing down while open and at the content
/// once closed; `list-style-type: none` hides it. The open body paints the
/// background `::details-content` gives it, below the summary.
#[test]
fn a_disclosure_marker_and_body_paint_from_their_parts() {
    use crate::geometry_cache::NodeGeometry;
    use crate::systems::controls::panels;

    let html = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; }
#d { width: 120px; }
#d::details-content { background-color: #00ff00; }
#h::marker { color: #ff0000; font-size: 16px; }
#plain { list-style-type: none; }
</style></head><body>
<details id="d" open><summary id="h">Head</summary><div style="height: 20px"></div></details>
<details id="q"><summary id="plain">Plain</summary></details>
</body></html>"#;
    let (mut world, entity) = input_canvas(html, 200, 200);
    let details = node_index(&world, entity, "#d");
    let summary = node_index(&world, entity, "#h");
    let plain = node_index(&world, entity, "#plain");
    let content = acacia_core::Rect {
        x: 40.0,
        y: 10.0,
        width: 60.0,
        height: 20.0,
    };
    let marker = |world: &acacia_ecs::World, node: u32| {
        let state = canvas(world, entity);
        let mut geo = NodeGeometry::default();
        panels::append_marker(&mut geo, state.view(), node, &content, 1.0);
        geo.control_rects
    };
    let body = |world: &acacia_ecs::World| {
        let state = canvas(world, entity);
        let rect = state.layout_rect(details).unwrap();
        let mut geo = NodeGeometry::default();
        panels::append_details_content(state.view(), &state.layout_tree, details, rect, 1.0, &mut geo);
        geo.control_rects
    };
    let near = |color: [f32; 4], want: [f32; 4]| color.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4);

    let open = marker(&world, summary);
    assert_eq!(open.len(), 8, "a 16px marker is eight rows tall");
    assert!(open.iter().all(|rect| near(rect.color, [1.0, 0.0, 0.0, 1.0])));
    assert!(open.iter().all(|rect| rect.position[0] >= 28.0 && rect.position[0] + rect.size[0] <= 36.0));
    assert!(open[0].size[0] > open[7].size[0], "an open marker points down");
    assert!(marker(&world, plain).is_empty(), "list-style-type: none hides the marker");

    let fill = body(&world);
    assert_eq!(fill.len(), 1);
    assert!(near(fill[0].color, [0.0, 1.0, 0.0, 1.0]));
    assert!((fill[0].size[0] - 120.0).abs() < 1e-3 && (fill[0].size[1] - 20.0).abs() < 1e-3);

    {
        let store = world.resource_mut::<crate::mounted::UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        for node in [summary, details] {
            state
                .live_node_mut(node)
                .unwrap()
                .clear_dirty(acacia_ui_layout::DirtyFlags::all());
        }
        assert!(state.live_node_mut(details).unwrap().remove_value("open"));
        assert!(
            state
                .view()
                .live_node(summary)
                .unwrap()
                .state()
                .dirty
                .contains(acacia_ui_layout::DirtyFlags::PAINT_DIRTY)
        );
        assert!(
            state
                .view()
                .live_node(details)
                .unwrap()
                .state()
                .dirty
                .contains(acacia_ui_layout::DirtyFlags::PAINT_DIRTY)
        );
    }
    let closed = marker(&world, summary);
    assert!(closed[4].size[0] > closed[0].size[0], "a closed marker points at the content");
    assert_eq!(closed[0].position[0], 28.0);
    assert!(body(&world).is_empty(), "a closed body paints nothing");
}

/// `::picker(select)` styles the picker the compiler builds, `::picker-icon`
/// colours a select's arrow or hides it, an option of a base-select select
/// draws its `::checkmark` while selected, and a `selectedcontent` in the
/// select's own button mirrors the selection while the select draws no label
/// of its own.
#[test]
fn select_parts_style_the_picker_icon_checkmark_and_selected_content() {
    use crate::geometry_cache::NodeGeometry;
    use crate::mounted::{MountedSelection, UISelectionKey};
    use crate::systems::controls::{self, select};

    let html = concat!(
        r#"<!DOCTYPE html><html><head><style>
#fancy { appearance: base-select; }
#fancy::picker(select) { z-index: 7; }
#fancy::picker-icon { color: #ff0000; }
#plain::picker-icon { content: none; }
option::checkmark { color: #00ff00; font-size: 10px; }
</style></head><body>"#,
        r#"<select id="fancy"><button id="face"><selectedcontent id="shown"></selectedcontent></button>"#,
        r#"<option id="a">Alpha</option><option id="b" selected>Beta</option></select>"#,
        r#"<select id="plain"><option id="c">Gamma</option></select></body></html>"#,
    );
    let (mut world, entity) = input_canvas(html, 300, 200);
    let [fancy, face, shown, a, b, plain, c] =
        ["#fancy", "#face", "#shown", "#a", "#b", "#plain", "#c"].map(|selector| node_index(&world, entity, selector));
    let near = |color: [f32; 4], want: [f32; 4]| color.iter().zip(want).all(|(x, y)| (x - y).abs() < 1e-4);
    {
        let state = canvas(&world, entity);
        let view = state.view();
        let picker = select::popup(view, fancy).unwrap();
        assert_eq!(state.style(picker).z_index, acacia_ui_style::ZIndex::Integer(7));
        let plain_picker = select::popup(view, plain).unwrap();
        assert_eq!(state.style(plain_picker).z_index, acacia_ui_style::ZIndex::Auto);

        assert_eq!(select::button(view, fancy), Some(face));
        assert_eq!(select::button(view, plain), None);
        assert_eq!(select::selected_content(view, fancy), Some(shown));
        assert_eq!(view.direct_text_content(shown).as_deref(), Some("Beta"));
        assert_eq!(controls::control_kind(view, face), None, "the select's face is no control");
        assert_eq!(controls::nearest_interactive_control(view, shown), Some(fancy));
        assert_eq!(controls::control_display_text(&state, fancy), None);
        assert_eq!(controls::control_display_text(&state, plain).as_deref(), Some("Gamma"));

        let rect = acacia_core::Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 20.0,
        };
        let mut icon = NodeGeometry::default();
        select::append_parts(&mut icon, view, fancy, &rect, 1.0);
        assert_eq!(icon.control_rects.len(), 3);
        assert!(icon.control_rects.iter().all(|r| near(r.color, [1.0, 0.0, 0.0, 1.0])));
        let mut hidden = NodeGeometry::default();
        select::append_parts(&mut hidden, view, plain, &rect, 1.0);
        assert!(hidden.control_rects.is_empty(), "content: none hides the icon");

        let content = acacia_core::Rect {
            x: 30.0,
            y: 0.0,
            width: 50.0,
            height: 20.0,
        };
        let checkmark = |option: u32| {
            let mut geo = NodeGeometry::default();
            select::append_checkmark(&mut geo, view, option, &content, 1.0);
            geo.control_rects
        };
        let mark = checkmark(b);
        assert!(!mark.is_empty());
        assert!(mark.iter().all(|r| near(r.color, [0.0, 1.0, 0.0, 1.0])));
        assert!(
            mark.iter()
                .all(|r| r.position[0] >= 20.0 && r.position[0] + r.size[0] <= 29.0),
            "the checkmark sits in the start padding, before the content"
        );
        assert!(checkmark(a).is_empty(), "an unselected option shows no checkmark");
        assert!(checkmark(c).is_empty(), "only a base-select select shows checkmarks");
    }

    let store = world.resource_mut::<crate::mounted::UIDocumentStore>();
    let state = store.get_mut(entity).unwrap();
    for option in [a, b] {
        state
            .live_node_mut(option)
            .unwrap()
            .clear_dirty(acacia_ui_layout::DirtyFlags::all());
    }
    assert!(state.live_node_mut(fancy).unwrap().set_selection(MountedSelection {
        index: None,
        keys: vec![UISelectionKey::Text("Alpha".to_owned())],
    }));
    assert_eq!(state.view().direct_text_content(shown).as_deref(), Some("Alpha"));
    for option in [a, b] {
        assert!(
            state
                .view()
                .live_node(option)
                .unwrap()
                .state()
                .dirty
                .contains(acacia_ui_layout::DirtyFlags::PAINT_DIRTY)
        );
    }
}

#[test]
fn details_default_summary_ordering_extra_summary_parts_and_accordion_name() {
    use crate::geometry_cache::NodeGeometry;
    use crate::systems::controls::{self, ControlKind, panels};

    let html = concat!(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; }
#no-sum > p:first-child { color: #00ff00; }
#flex-sum { display: flex; }
#hidden-body::details-content { display: none; }
</style></head><body>"#,
        r#"<details id="no-sum"><p id="p1">Body</p></details>"#,
        r#"<details id="reordered" open><p id="before" style="height: 20px;">Before</p>"#,
        r#"<summary id="first" style="height: 20px;">First</summary>"#,
        r#"<summary id="second" style="height: 20px;">Second</summary></details>"#,
        r#"<details id="flex-details" open><summary id="flex-sum">Flex</summary><p>B</p></details>"#,
        r#"<details id="hidden-body" open><summary>Head</summary><p id="hidden-p">Hidden</p></details>"#,
        r#"<details id="acc-a" name="grp" open><summary>A</summary><p>Body A</p></details>"#,
        r#"<details id="acc-b" name="grp" open><summary>B</summary><p>Body B</p></details>"#,
        r#"</body></html>"#,
    );
    let (mut world, entity) = input_canvas(html, 300, 300);
    let [no_sum, p1, reordered, before, first, second, flex_sum, hidden_p, acc_a, acc_b] = [
        "#no-sum",
        "#p1",
        "#reordered",
        "#before",
        "#first",
        "#second",
        "#flex-sum",
        "#hidden-p",
        "#acc-a",
        "#acc-b",
    ]
    .map(|sel| node_index(&world, entity, sel));

    {
        let state = canvas(&world, entity);
        let view = state.view();
        // A `<details>` with no authored `<summary>` gets a default "Details" summary
        // without disturbing authored `:first-child` matching.
        let default_sum = panels::details_summary(view, no_sum).expect("default summary synthesized");
        assert_eq!(view.direct_text_content(default_sum).as_deref(), Some("Details"));
        assert_eq!(controls::control_kind(view, default_sum), Some(ControlKind::Disclosure));
        assert!(state.style(p1).color.g > 0.99, "p1 still matches :first-child");
        assert_eq!(state.style(p1).display, acacia_ui_style::Display::None);

        // First direct `<summary>` renders above preceding content; second `<summary>` is ordinary content.
        let first_rect = state.layout_rect(first).unwrap();
        let before_rect = state.layout_rect(before).unwrap();
        assert!(
            first_rect.y < before_rect.y,
            "first summary ({first_rect:?}) must lay out above preceding content ({before_rect:?})"
        );
        assert_eq!(controls::control_kind(view, first), Some(ControlKind::Disclosure));
        assert_eq!(controls::control_kind(view, second), None);

        // `display: flex` on summary suppresses its `::marker`.
        let content = acacia_core::Rect {
            x: 40.0,
            y: 10.0,
            width: 60.0,
            height: 20.0,
        };
        let mut geo = NodeGeometry::default();
        panels::append_marker(&mut geo, view, flex_sum, &content, 1.0);
        assert!(geo.control_rects.is_empty(), "non-list-item summary draws no marker");

        // `::details-content { display: none }` hides the open body.
        assert_eq!(state.style(hidden_p).display, acacia_ui_style::Display::None);

        // Initial `name` exclusivity keeps only the first open `<details>` open.
        assert!(panels::expanded(view, acc_a));
        assert!(!panels::expanded(view, acc_b));
    }

    // Closing `reordered` hides the second `<summary>` too; opening `acc-b` closes `acc-a`.
    {
        let store = world.resource_mut::<crate::mounted::UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        panels::set_expanded(state, reordered, false);
        panels::set_expanded(state, acc_b, true);
        crate::systems::style::settle_pending_styles(state);
    }
    let state = canvas(&world, entity);
    assert_eq!(state.style(first).display, acacia_ui_style::Display::ListItem);
    assert_eq!(state.style(second).display, acacia_ui_style::Display::None);
    assert!(!panels::expanded(state.view(), acc_a));
    assert!(panels::expanded(state.view(), acc_b));
}

/// An `<input>` button is as wide as the label it shows, as a `<button>`
/// holding the same words is, a `value` written later lays it out again, and
/// a hidden input takes no room at all (HTML §4.10.5.1).
#[test]
fn an_input_button_is_as_wide_as_its_label() {
    let html = concat!(
        r#"<!DOCTYPE html><html><head><style>body { margin: 0; }</style></head><body>"#,
        r#"<div><input id="i" type="submit" value="Send it"></div><div><button id="b">Send it</button></div>"#,
        r#"<input id="h" type="hidden" value="secret"></body></html>"#,
    );
    let (mut world, entity) = input_canvas(html, 640, 480);
    let [input, button, hidden] = ["#i", "#b", "#h"].map(|selector| node_index(&world, entity, selector));
    let first = {
        let state = canvas(&world, entity);
        let first = state.layout_rect(input).unwrap();
        assert!(
            first.width > 20.0 && first.width < 200.0,
            "the label is laid out: {first:?}"
        );
        let button = state.layout_rect(button).unwrap();
        assert_close(first.width, button.width, "label width");
        assert_close(first.height, button.height, "label height");
        assert!(
            state
                .layout_rect(hidden)
                .is_none_or(|rect| rect.width == 0.0 && rect.height == 0.0)
        );
        first
    };
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .live_node_mut(input)
        .unwrap()
        .set_value("value", "Send it now, please");
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let relabeled = canvas(&world, entity).layout_rect(input).unwrap();
    assert!(relabeled.width > first.width + 20.0, "{first:?} {relabeled:?}");
}

fn absolute_rect_of(world: &World, entity: acacia_core::Entity, selector: &str) -> [f32; 4] {
    let state = canvas(world, entity);
    let idx = node_index(world, entity, selector);
    let rect = crate::systems::coordinates::absolute_layout_rect(
        state.view(),
        &state.layout_tree,
        &state.inline_layout,
        idx,
    )
    .unwrap();
    [rect.x, rect.y, rect.width, rect.height]
}

/// Chrome 156 centres a non-flex button's content vertically (HTML § 15.5.4).
#[test]
fn a_tall_button_centres_its_content_vertically() {
    let (world, entity) = input_canvas(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; }
button { display: block; width: 100px; height: 40px; margin: 0; padding: 0; border: 0; }
#l { display: inline-block; width: 20px; height: 10px; }
</style></head><body><button id="b"><span id="l"></span></button></body></html>"#,
        200,
        100,
    );
    let button = absolute_rect_of(&world, entity, "#b");
    let label = absolute_rect_of(&world, entity, "#l");
    assert_eq!(button[3], 40.0);
    let centre = |rect: [f32; 4]| rect[1] + rect[3] / 2.0;
    assert!((centre(label) - centre(button)).abs() < 0.5, "{label:?} in {button:?}");
}

/// An unsized text input is 20 characters wide and one line tall in its
/// content box (HTML § 4.10.5.1.2); the default padding and border are
/// Chrome 156's 2px 3px plus 1px.
#[test]
fn an_unsized_text_input_is_twenty_characters_wide() {
    let (world, entity) = input_canvas(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; }
input { font: 16px monospace; line-height: 20px; }
#ruler { width: 20ch; height: 1px; font: 16px monospace; }
</style></head><body><input id="i"><div id="ruler"></div></body></html>"#,
        400,
        200,
    );
    let input = absolute_rect_of(&world, entity, "#i");
    let ruler = absolute_rect_of(&world, entity, "#ruler");
    assert!((input[2] - (ruler[2] + 8.0)).abs() < 0.01, "{input:?} vs {ruler:?}");
    assert_eq!(input[3], 20.0 + 2.0 * 2.0 + 2.0);
}

#[test]
fn input_size_and_textarea_cols_rows_drive_intrinsic_box_size() {
    let (world, entity) = input_canvas(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; }
input, textarea { font: 16px monospace; line-height: 20px; }
#r10 { width: 10ch; height: 1px; font: 16px monospace; }
#r12 { width: 12ch; height: 1px; font: 16px monospace; }
#r20 { width: 20ch; height: 1px; font: 16px monospace; }
</style></head><body>
<input id="sized" size="10">
<textarea id="ta-default"></textarea>
<textarea id="ta-sized" cols="12" rows="4">Some prefilled text that is much wider than twelve columns</textarea>
<div id="r10"></div><div id="r12"></div><div id="r20"></div>
</body></html>"#,
        600,
        400,
    );
    let sized = absolute_rect_of(&world, entity, "#sized");
    let ta_default = absolute_rect_of(&world, entity, "#ta-default");
    let ta_sized = absolute_rect_of(&world, entity, "#ta-sized");
    let r10 = absolute_rect_of(&world, entity, "#r10");
    let r12 = absolute_rect_of(&world, entity, "#r12");
    let r20 = absolute_rect_of(&world, entity, "#r20");

    // input has 2px border + 1px/2px padding -> +8px width, +6px height
    assert!((sized[2] - (r10[2] + 8.0)).abs() < 0.01, "{sized:?} vs {r10:?}");
    assert_eq!(sized[3], 20.0 + 6.0);
    // textarea has 1px border + 2px padding -> +6px width, +6px height
    assert!((ta_default[2] - (r20[2] + 6.0)).abs() < 0.01, "{ta_default:?} vs {r20:?}");
    assert_eq!(ta_default[3], 2.0 * 20.0 + 6.0);
    assert!((ta_sized[2] - (r12[2] + 6.0)).abs() < 0.01, "{ta_sized:?} vs {r12:?}");
    assert_eq!(ta_sized[3], 4.0 * 20.0 + 6.0);
}

#[test]
fn select_meter_search_and_range_use_html_ua_defaults() {
    let (world, entity) = input_canvas(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; }
#sel-wide, #sel-short { font: 16px monospace; line-height: 20px; }
#m { font-size: 16px; }
#srch { width: 100px; }
</style></head><body>
<select id="sel-short"><option>Hi</option></select>
<select id="sel-wide"><option>Hi</option><option>Much wider option label</option></select>
<meter id="m"></meter>
<input id="srch" type="search">
<input id="rng" type="range">
</body></html>"#,
        600,
        400,
    );
    let sel_short = absolute_rect_of(&world, entity, "#sel-short");
    let sel_wide = absolute_rect_of(&world, entity, "#sel-wide");
    let meter = absolute_rect_of(&world, entity, "#m");
    let search = absolute_rect_of(&world, entity, "#srch");
    let range = absolute_rect_of(&world, entity, "#rng");

    // Select height is 1 line + 2px padding + 2px border; width grows with widest option.
    assert_eq!(sel_short[3], 20.0 + 4.0);
    assert_eq!(sel_wide[3], 20.0 + 4.0);
    assert!(sel_wide[2] > sel_short[2] + 40.0, "{sel_wide:?} vs {sel_short:?}");
    // Meter is 5em x 1em.
    assert_eq!((meter[2], meter[3]), (80.0, 16.0));
    // Search input uses border-box so width: 100px stays 100px outer width.
    assert_eq!(search[2], 100.0);
    // Range input has 129x16 size and 2px margin.
    assert_eq!((range[2], range[3]), (129.0, 16.0));
    let state = canvas(&world, entity);
    let rng = node_index(&world, entity, "#rng");
    assert_eq!(
        state.style(rng).margin,
        acacia_ui_style::Sides::all(acacia_ui_style::LengthPercentageAuto::Px(2.0))
    );
}

#[test]
fn keyframe_lh_unit_snaps_normal_line_height_to_device_pixels() {
    use acacia_text::{FontMetrics, FontUnitMetrics};
    use acacia_ui_style::{ComputedStyle, MediaEnvironment, parse_stylesheet};
    use acacia_text::FontStyle;

    struct Spaced;
    impl FontMetrics for Spaced {
        fn unit_metrics(&self, _: &str, _: u16, _: FontStyle) -> FontUnitMetrics {
            FontUnitMetrics {
                ascent: Some(0.75),
                descent: Some(0.25),
                line_gap: Some(0.375),
                ..FontUnitMetrics::default()
            }
        }
    }

    let sheet = parse_stylesheet(
        "@keyframes slide { from { width: 0px; } to { width: 1lh; } } .box { animation: slide 1s linear; }",
    )
    .unwrap();
    let style = ComputedStyle {
        font_size: 20.0,
        animation_name: vec![Some("slide".to_owned())],
        animation_duration: vec![1.0],
        ..Default::default()
    };

    let sample_end = |resolution: f32| {
        let media = MediaEnvironment {
            resolution,
            ..MediaEnvironment::default()
        };
        let inputs = crate::systems::style::motion::compile_animation_inputs(
            std::slice::from_ref(&sheet),
            &style,
            media,
            &Spaced,
        );
        let track = &inputs[0].tracks[0];
        let sampled = track.curve.sample(1.0);
        let mut out = style.clone();
        let id = track.target.longhand().expect("width longhand");
        acacia_ui_style::descriptor(id)
            .expect("descriptor")
            .set_animatable_value(&mut out, &sampled);
        match out.width {
            acacia_ui_style::LengthPercentageAuto::Px(px) => px,
            other => panic!("expected px width, got {other:?}"),
        }
    };
    // At 20px: ascent=15, descent=5, gap=7.5 -> 1x snaps gap to 8 (28px); 2x keeps 7.5 (27.5px).
    assert_eq!(sample_end(1.0), 28.0);
    assert_eq!(sample_end(2.0), 27.5);
}
