use super::*;
use acacia_core::Entity;
use acacia_ui_api::UIBindingId;
use acacia_ui_mount::{UIBindingValue, UISelectionKey, UIWorldViews};
use {acacia_ui_input::test_support::keyed, acacia_ui_input::test_support::tree};

pub(super) fn document_structure() {
    for tag in [
        "div",
        "section",
        "header",
        "footer",
        "nav",
        "main",
        "aside",
        "article",
        "h4",
        "h5",
        "h6",
        "ul",
        "ol",
        "li",
        "dl",
        "dt",
        "dd",
        "blockquote",
        "address",
        "pre",
        "form",
        "fieldset",
        "legend",
        "figure",
        "figcaption",
        "hgroup",
        "search",
    ] {
        let markup = format!(
            r#"<!DOCTYPE html><html><head><style>.box {{ width: 81px; height: 24px; padding: 0; border-width: 0; margin: 0; }}</style></head><body><{tag} id="box" acacia-id="identity" class="box" style="height: 32px"></{tag}></body></html>"#
        );
        let (world, entity) = input_canvas(&markup, 200, 100);
        let node = node_index(&world, entity, "#box");
        let state = canvas(&world, entity);
        let layout = state.layout_rect(&world, node).unwrap();
        assert_eq!([layout.width, layout.height], [81.0, 32.0], "{tag}");
        assert_eq!(
            state.element_handle(&world, "identity"),
            state.element_handle(&world, "box")
        );
    }
    {
        // A span is inline: CSS 2.1 §10.3.1 and §10.6.1 leave width and height
        // without effect on it, and an inline-block span takes both.
        let markup = concat!(
            r#"<!DOCTYPE html><html><head><style>.box { width: 81px; height: 32px; }</style></head><body>"#,
            r#"<span id="inline" class="box"></span>"#,
            r#"<span id="atomic" class="box" style="display: inline-block"></span>"#,
            r#"</body></html>"#,
        );
        let (world, entity) = input_canvas(markup, 200, 100);
        let state = canvas(&world, entity);
        let inline = node_index(&world, entity, "#inline");
        assert_eq!(state.style(&world, inline).display, acacia_ui_style::Display::Inline);
        assert_eq!(state.layout_rect(&world, inline).unwrap().width, 0.0, "span");
        let atomic = state
            .layout_rect(&world, node_index(&world, entity, "#atomic"))
            .unwrap();
        assert_eq!([atomic.width, atomic.height], [81.0, 32.0], "inline-block span");
    }
    {
        let markup = concat!(
            r#"<!DOCTYPE html><html><head><style>"#,
            r#".box { width: 81px; border-width: 0; margin: 0; }"#,
            r#"</style></head><body>"#,
            r#"<hr id="box" class="box" style="height: 4px">"#,
            r#"</body></html>"#,
        );
        let (world, entity) = input_canvas(markup, 200, 100);
        let layout = canvas(&world, entity)
            .layout_rect(&world, node_index(&world, entity, "#box"))
            .unwrap();
        assert_eq!([layout.width, layout.height], [81.0, 4.0], "hr");
    }
    {
        let markup = concat!(
            r#"<!DOCTYPE html><html><body>"#,
            r#"<div id="hid" hidden style="width: 40px; height: 20px;"></div>"#,
            r#"<div id="rtl" dir="rtl"></div><div id="auto" dir="auto"></div>"#,
            r#"</body></html>"#,
        );
        let (world, entity) = input_canvas(markup, 100, 100);
        let state = canvas(&world, entity);
        let hid = node_index(&world, entity, "#hid");
        assert_eq!(state.style(&world, hid).display, acacia_ui_style::Display::None);
        let rtl = node_index(&world, entity, "#rtl");
        assert_eq!(state.style(&world, rtl).direction, acacia_text::Direction::Rtl);
        let auto = node_index(&world, entity, "#auto");
        assert_eq!(
            state.style(&world, auto).unicode_bidi,
            acacia_text::UnicodeBidi::Plaintext
        );
    }
    let (mut mat_world, mat_entity) = input_canvas(
        r#"<!DOCTYPE html><html><body><div id="fx"
            style='-acacia-material: url("fx.mat"); width: 32px; height: 24px;'></div></body></html>"#,
        100,
        100,
    );
    let mat_node = node_index(&mat_world, mat_entity, "#fx");
    assert_eq!(
        UIWorldViews::new(&mat_world)
            .tree(&canvas(&mat_world, mat_entity))
            .material_source(mat_node),
        acacia_ui_style::MaterialSource::Url("fx.mat".into())
    );
    ui_paint_system(&mut mat_world);
    assert!(
        mat_world
            .resource::<acacia_ui_paint::UIDrawList>()
            .layers
            .chains()
            .any(|(_, chain)| matches!(chain, [acacia_ui_paint::UIEffect::Shader(_)])),
        "an authored material must emit a UIEffect::Shader layer"
    );
    external_stylesheets_mount_in_authored_order_when_second_loads_first();
    changed_linked_document_replacement_reuses_key_and_requests_relative_css();
}

pub(super) fn document_text() {
    {
        let markup = concat!(
            r#"<!DOCTYPE html><html><head><title>Doc</title><meta name="description"></head><body>"#,
            r#"<title id="t">Inline</title><meta id="m" name="inline">"#,
            r#"<output id="out">42</output>"#,
            r#"</body></html>"#,
        );
        let (world, entity) = input_canvas(markup, 200, 100);
        let state = canvas(&world, entity);
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#t")).display,
            acacia_ui_style::Display::None
        );
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#m")).display,
            acacia_ui_style::Display::None
        );
        let out = node_index(&world, entity, "#out");
        assert_eq!(state.style(&world, out).unicode_bidi, acacia_text::UnicodeBidi::Isolate);
        assert_eq!(state.direct_text_content(&world, out).as_deref(), Some("42"));
    }
    for tag in [
        "label", "p", "h1", "h2", "h3", "a", "b", "strong", "i", "em", "u", "s", "small", "code", "sub", "sup", "abbr",
        "bdi", "bdo", "cite", "data", "del", "dfn", "ins", "mark", "q", "samp", "time", "var",
    ] {
        let markup = format!(
            r#"<!DOCTYPE html><html><body><{tag} id="text" style="width: 160px; height: 32px; font-size: 16px">Ab</{tag}></body></html>"#
        );
        let (mut world, entity) = input_canvas(&markup, 200, 100);
        let node = node_index(&world, entity, "#text");
        assert_eq!(
            canvas(&world, entity).direct_text_content(&world, node).as_deref(),
            Some("Ab")
        );
        ui_paint_system(&mut world);
        assert!(
            !world.resource::<UIDrawList>().text_instances.is_empty(),
            "{tag} must paint glyphs"
        );
    }
    let (world, entity) = input_canvas(
        concat!(
            r#"<!DOCTYPE html><html><body>"#,
            r#"<div id="br-box" style="width: 200px; font-size: 16px; line-height: 20px;">"#,
            r#"A<br>B</div>"#,
            r#"<div id="wbr-box" style="width: 70px; font-size: 16px; line-height: 20px;">"#,
            r#"super<wbr>califragilistic</div>"#,
            r#"</body></html>"#,
        ),
        300,
        200,
    );
    let state = canvas(&world, entity);
    assert!(
        state
            .layout_rect(&world, node_index(&world, entity, "#br-box"))
            .unwrap()
            .height
            >= 39.0
    );
    assert!(
        state
            .layout_rect(&world, node_index(&world, entity, "#wbr-box"))
            .unwrap()
            .height
            >= 39.0
    );
}

/// `lang` states the language of an element's content: the elements under it
/// inherit it, `lang=""` marks it unknown, and `text-transform` cases the text
/// by it, so Turkish `i` upper cases to the dotted capital and English `i` does
/// not.
pub(super) fn content_language() {
    let (world, entity) = input_canvas(
        concat!(
            "<!DOCTYPE html><html><head><style>",
            "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
            "body { flex-direction: column; }",
            "div { display: flex; width: 320px; font-size: 16px; line-height: 20px; text-transform: uppercase; }",
            "</style></head><body>",
            "<div id=\"tr\" lang=\"tr\"><div id=\"inherited\">i</div><div id=\"unknown\" lang=\"\">i</div></div>",
            "<div id=\"en\" lang=\"en\">i</div><div id=\"dotted\">\u{0130}</div>",
            "</body></html>",
        ),
        640,
        320,
    );
    let state = canvas(&world, entity);
    let language = |selector| {
        state
            .style(&world, node_index(&world, entity, selector))
            .language
            .clone()
    };
    assert_eq!(language("#tr").as_deref(), Some("tr"));
    assert_eq!(language("#inherited").as_deref(), Some("tr"));
    assert_eq!(language("#unknown"), None, "lang=\"\" marks the language unknown");
    assert_eq!(language("#en").as_deref(), Some("en"));
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let first_glyph = |selector| {
        let text = view.children(node_index(&world, entity, selector))[0];
        state.shaped_text(&world, text).expect("shaped text").lines[0].glyphs[0].glyph_id
    };
    assert_eq!(
        first_glyph("#inherited"),
        first_glyph("#dotted"),
        "Turkish i upper cases to the dotted capital"
    );
    assert_ne!(
        first_glyph("#inherited"),
        first_glyph("#en"),
        "English i upper cases to a plain I"
    );
}

pub(super) fn document_images() {
    an_img_paints_the_image_its_src_names();
    object_fit_and_position_reach_paint_as_the_replaced_placement();
    an_attached_surface_is_replaced_content_and_outranks_an_authored_src();
    vector_image::an_img_naming_a_vector_image_fills_its_drawing_over_its_box();
    vector_image::cover_cuts_the_drawing_off_at_its_box();
    let (mut world, entity) = input_canvas(
        r#"<!DOCTYPE html><html><body><img src="photo.png" alt="Mountain"></body></html>"#,
        100,
        100,
    );
    let tree = semantics(&mut world, entity);
    assert_eq!(named(&tree, "Mountain").role, acacia_ui_mount::UISemanticRole::Image);
}

pub(super) fn vector_paths() {
    vector_path::authored_path_repaints_after_attribute_changes_and_keeps_canvas_state();
    vector_path::a_filled_path_paints_its_inside_under_its_stroke();
    vector_path::a_default_svg_path_fills_black_with_no_stroke();
}

/// `circle`, `line` and `rect` become paths built from their geometry
/// attributes, the `svg`'s `viewBox` maps that user space onto the element's
/// box, and the presentation attributes give each shape its paint, cap and
/// join.
pub(super) fn svg_shapes() {
    let (mut world, entity) = input_canvas(
        r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; }
svg { display: block; width: 48px; height: 48px; }
</style></head><body><svg viewBox="0 0 24 24">
<circle id="circle" cx="12" cy="12" r="5" fill="#ff0000"></circle>
<line id="butt" x1="2" y1="2" x2="22" y2="2" stroke="#00ff00" stroke-width="2"></line>
<line id="square" x1="2" y1="4" x2="22" y2="4" stroke="#ffff00" stroke-width="2"
    stroke-linecap="square" stroke-linejoin="bevel"></line>
<rect id="rect" x="2" y="14" width="20" height="8" rx="2" fill="#0000ff"></rect>
</svg></body></html>"##,
        100,
        100,
    );
    ui_paint_system(&mut world);
    let [circle, butt, square, rect] =
        ["#circle", "#butt", "#square", "#rect"].map(|selector| node_index(&world, entity, selector));
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    assert_eq!(
        view.svg_path(circle),
        Some("M 7 12 A 5 5 0 1 0 17 12 A 5 5 0 1 0 7 12 Z")
    );
    assert_eq!(view.svg_path(butt), Some("M 2 2 L 22 2"));
    assert_eq!(
        view.svg_path(rect),
        Some("M 4 14 H 20 A 2 2 0 0 1 22 16 V 20 A 2 2 0 0 1 20 22 H 4 A 2 2 0 0 1 2 20 V 16 A 2 2 0 0 1 4 14 Z")
    );
    assert_eq!(
        state.style(&world, butt).stroke_linecap,
        acacia_ui_style::StrokeLinecap::Butt
    );
    assert_eq!(
        state.style(&world, square).stroke_linecap,
        acacia_ui_style::StrokeLinecap::Square
    );
    assert_eq!(
        state.style(&world, square).stroke_linejoin,
        acacia_ui_style::StrokeLinejoin::Bevel
    );

    let list = world.resource::<UIDrawList>();
    let horizontal = |rgb: [f32; 3]| {
        let xs: Vec<f32> = list
            .path_vertices
            .iter()
            .filter(|vertex| (0..3).all(|channel| (vertex.color[channel] - rgb[channel]).abs() < 1e-4))
            .map(|vertex| vertex.position[0])
            .collect();
        assert!(!xs.is_empty(), "a shape paints in {rgb:?}");
        let min = xs.iter().copied().fold(f32::INFINITY, f32::min);
        let max = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        (min, max)
    };
    let (left, right) = horizontal([1.0, 0.0, 0.0]);
    assert!(
        ((left + right) * 0.5 - 24.0).abs() < 0.05,
        "the viewBox centre lands on the box centre: {left}..{right}"
    );
    assert!(
        (20.0..=23.0).contains(&(right - left)),
        "the viewBox scales the r=5 circle by two: {left}..{right}"
    );
    let (butt_left, butt_right) = horizontal([0.0, 1.0, 0.0]);
    let (square_left, square_right) = horizontal([1.0, 1.0, 0.0]);
    assert!(
        (square_right - square_left) - (butt_right - butt_left) > 1.5,
        "a square cap reaches past the ends a butt cap stops at"
    );
    horizontal([0.0, 0.0, 1.0]);
}

pub(super) fn draw_lists() {
    acacia_ui_draw::test_support::draw_list::a_draw_list_paints_its_shapes_in_order_and_its_text_over_them();
    acacia_ui_draw::test_support::draw_list::draw_list_text_follows_the_element_font();
    acacia_ui_draw::test_support::draw_list::an_empty_list_clears_what_the_element_drew();
    acacia_ui_mount::test_support::systems::draw_list::only_a_canvas_element_takes_a_list_it_can_draw();
    let (world, entity) = input_canvas(
        r#"<!DOCTYPE html><html><body><canvas id="c"></canvas></body></html>"#,
        400,
        200,
    );
    let node = node_index(&world, entity, "#c");
    let state = canvas(&world, entity);
    // HTML §15.4.1 leaves a canvas at the initial `display: inline`, and an
    // unsized one is 300 by 150 (HTML §4.12.5).
    assert_eq!(state.style(&world, node).display, acacia_ui_style::Display::Inline);
    let layout = state.layout_rect(&world, node).unwrap();
    assert_eq!([layout.width, layout.height], [300.0, 150.0]);
}

pub(super) fn accessibility() {
    an_author_states_the_meaning_the_engine_cannot_derive();
    control_state_and_value_are_the_mounted_state_input_drives();
    only_what_the_runtime_can_carry_out_is_offered();
    hidden_elements_are_not_announced_and_a_visible_descendant_returns();
}

pub(super) fn controls() {
    a_form_attribute_names_the_form_a_control_belongs_to();
    authored_control_appearance_keeps_toggle_input_and_checked_children();
    authored_control_appearance_keeps_slider_drag_and_keys_inside_its_content_track();
    authored_control_appearance_preserves_text_caret_and_selection();
    restoring_native_appearance_repaints_control_decoration();
    native_toggle_click_flips_checked_state();
    native_disabled_toggle_ignores_click();
    native_slider_click_on_track_sets_value();
    native_slider_keys_step_the_value();
    native_text_input_focus_type_and_edit();
    {
        let (world, entity) = input_canvas(
            concat!(
                r#"<!DOCTYPE html><html><body>"#,
                r#"<input id="pin" type="text" inputmode="numeric">"#,
                r#"<input id="dec" inputmode="decimal">"#,
                r#"</body></html>"#,
            ),
            200,
            100,
        );
        let state = canvas(&world, entity);
        let pin = node_index(&world, entity, "#pin");
        let dec = node_index(&world, entity, "#dec");
        assert_eq!(state.value_at(&world, pin, "inputmode").as_deref(), Some("numeric"));
        assert_eq!(state.value_at(&world, dec, "inputmode").as_deref(), Some("decimal"));
    }
    numeric_input_validates_drafts_steps_and_clamps_through_the_numeric_surface();
    password_concealment_keeps_source_caret_and_semantic_value_separate();
    search_clears_by_escape_or_its_derived_button_and_undo_restores_text();
    a_read_only_field_copies_but_neither_cuts_nor_takes_typing();
    inputmode_hints_a_keyboard_without_filtering_typing_or_paste();
    a_maxlength_stops_a_field_taking_typed_text_at_it();
    textarea_enter_edits_and_control_enter_submits_the_multiline_value();
    empty_input_paints_its_placeholder_without_entering_the_document();
    native_button_click_still_dispatches_click_event();
    radio_progress::a_radio_group_normalizes_authored_selection_and_arrows_wrap_past_disabled_members();
    radio_progress::progress_paint_and_accessibility_share_the_clamped_value_and_indeterminate_state();
    select_options::select_arrows_skip_disabled_options_and_open_navigation_cancels_without_committing();
    select_options::multiple_select_toggles_independent_keys_and_exposes_option_semantics();
    select_options::select_label_is_shaped_from_selection_and_trigger_toggles_its_existing_popup();
    {
        let (world, entity) = input_canvas(
            concat!(
                r#"<!DOCTYPE html><html><head><style>"#,
                r#"html, body { margin: 0; }"#,
                r#"input, textarea { font: 16px monospace; line-height: 20px; }"#,
                r#"meter { font-size: 16px; }"#,
                r#"</style></head><body>"#,
                r#"<input id="sized" size="10">"#,
                r#"<textarea id="ta" cols="12" rows="3"></textarea>"#,
                r#"<meter id="m"></meter>"#,
                r#"</body></html>"#,
            ),
            400,
            200,
        );
        let state = canvas(&world, entity);
        let sized = state.layout_rect(&world, node_index(&world, entity, "#sized")).unwrap();
        let ta = state.layout_rect(&world, node_index(&world, entity, "#ta")).unwrap();
        let meter = state.layout_rect(&world, node_index(&world, entity, "#m")).unwrap();
        assert!(sized.width > 0.0 && ta.width > sized.width);
        assert_eq!(ta.height, 3.0 * 20.0 + 6.0);
        assert_eq!([meter.width, meter.height], [80.0, 16.0]);
    }
}

pub(super) fn actions() {
    aria_keyshortcuts_is_a_label_only();
    a_release_over_a_compatible_target_drops_on_it_and_then_ends();
    event_delivery::a_listening_ancestor_receives_a_copy_naming_where_it_happened();
    event_delivery::an_element_an_event_stops_at_hears_it_and_ends_the_way_up();
}

pub(super) fn focus() {
    an_element_written_focusable_takes_focus_from_a_press();
    an_element_naming_a_place_takes_it_ahead_of_the_written_order();
    a_modal_scope_takes_focus_to_the_element_it_starts_on();
    for (direction, key) in [
        ("left", "ArrowLeft"),
        ("right", "ArrowRight"),
        ("up", "ArrowUp"),
        ("down", "ArrowDown"),
    ] {
        let markup = format!(
            r##"<!DOCTYPE html><html><head><style>html, body {{ margin: 0; }} button {{ width: 80px; height: 24px; }}</style></head><body><button id="a" style="nav-{direction}: #b;"></button><button id="b"></button></body></html>"##
        );
        let (mut world, entity) = navigation_world(&markup);
        // A press takes no focus to a button, as in Slint; Tab brings it to #a.
        tab_key(&mut world);
        tap_key(&mut world, &[], key);
        assert_eq!(
            focused(&world, entity),
            Some(node_index(&world, entity, "#b")),
            "{direction}"
        );
    }
}

pub(super) fn popups() {
    acacia_ui_input::test_support::popup_authored::moving_between_tooltip_anchors_starts_a_new_delay_and_leaving_closes_it();
    acacia_ui_input::test_support::popup_authored::context_click_opens_at_the_pointer_without_dismissing_its_own_menu();
    acacia_ui_input::test_support::popup_authored::authored_dialog_submission_closes_and_restores_focus();
    an_open_popup_is_placed_against_the_anchor_it_was_given();
    escape_closes_the_topmost_popup_that_asked_for_it();
    acacia_ui_input::test_support::popup_authored::a_menu_without_room_is_clamped_into_the_window_rather_than_flipped();
    acacia_ui_input::test_support::popup_authored::an_element_keeping_its_secondary_press_raises_no_menu_around_it();
}

pub(super) fn collections() {
    virtual_list::fixed_virtual_list_bounds_projection_recycles_and_keeps_absolute_indices();
    virtual_list::variable_virtual_list_corrects_estimates_without_moving_the_visible_record();
    acacia_ui_mount::test_support::systems::table::table_virtual_rows_use_the_header_origin_and_shared_column_widths();
    acacia_ui_input::test_support::table::table_pointer_and_keyboard_sort_preserve_keys_and_source_records();
    tree::tree_keyboard_expands_and_navigates_the_hierarchy();
    keyed::keyed_focus_restores_the_local_control_after_recycling_and_respects_new_focus();
    keyed::keyed_multiple_selection_ranges_follow_logical_rows();
    {
        let (world, entity) = input_canvas(
            concat!(
                r#"<!DOCTYPE html><html><body><table id="t">"#,
                r#"<caption id="cap">C</caption>"#,
                r#"<colgroup id="cg" span="2"><col id="col" span="3"></colgroup>"#,
                r#"<thead id="thg"><tr id="hr"><th id="hc">H</th></tr></thead>"#,
                r#"<tbody id="tbg"><tr id="dr"><td id="dc" colspan="1" rowspan="1">D</td></tr></tbody>"#,
                r#"<tfoot id="tfg"><tr><td>F</td></tr></tfoot>"#,
                r#"</table></body></html>"#,
            ),
            200,
            100,
        );
        let state = canvas(&world, entity);
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#t")).display,
            acacia_ui_style::Display::Table
        );
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#cap")).display,
            acacia_ui_style::Display::TableCaption
        );
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#cg")).display,
            acacia_ui_style::Display::TableColumnGroup
        );
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#col")).display,
            acacia_ui_style::Display::TableColumn
        );
        assert_eq!(
            state
                .value_at(&world, node_index(&world, entity, "#col"), "span")
                .as_deref(),
            Some("3")
        );
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#thg")).display,
            acacia_ui_style::Display::TableHeaderGroup
        );
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#tbg")).display,
            acacia_ui_style::Display::TableRowGroup
        );
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#tfg")).display,
            acacia_ui_style::Display::TableFooterGroup
        );
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#hr")).display,
            acacia_ui_style::Display::TableRow
        );
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#hc")).display,
            acacia_ui_style::Display::TableCell
        );
        assert_eq!(
            state.style(&world, node_index(&world, entity, "#dc")).display,
            acacia_ui_style::Display::TableCell
        );
    }
}

pub(super) fn inert() {
    acacia_ui_mount::test_support::systems::inert::an_inert_subtree_takes_no_hit_focus_or_place_in_the_tree();
}

pub(super) fn table_header_scope() {
    let (mut world, entity) = input_canvas(
        concat!(
            r#"<!DOCTYPE html><html><body><table>"#,
            r#"<tr><th></th><th>A</th></tr>"#,
            r#"<tr><th>Column</th><td>1</td></tr>"#,
            r#"<tr><td>2</td><th scope="ROW">Row</th></tr>"#,
            r#"<tr><td>3</td><th scope="sideways">Plain</th></tr>"#,
            r#"<tr><th scope="col">Scoped</th><td>4</td></tr>"#,
            r#"</table></body></html>"#,
        ),
        200,
        200,
    );
    let tree = semantics(&mut world, entity);
    let role = |name| named(&tree, name).role;
    assert_eq!(role("Row"), acacia_ui_mount::UISemanticRole::RowHeader);
    assert_eq!(role("Scoped"), acacia_ui_mount::UISemanticRole::ColumnHeader);
    assert_eq!(
        role("Plain"),
        acacia_ui_mount::UISemanticRole::Cell,
        "an unknown scope leaves the header rule, and data shares its row and column"
    );
}

pub(super) fn components() {
    let markup = r#"<!DOCTYPE html><html><head><acacia-component name="x-card"><acacia-param name="title" default="Fallback"></acacia-param><label class="title">$title</label></acacia-component></head><body><div id="one"><x-card></x-card></div><div id="two"><x-card title="Ready"></x-card></div></body></html>"#;
    let (mut world, entity) = input_canvas(markup, 200, 100);
    let state = canvas(&world, entity);
    let titles = [
        state.query_selector(&world, "#one .title").unwrap(),
        state.query_selector(&world, "#two .title").unwrap(),
    ];
    assert_eq!(
        state.direct_text_content(&world, titles[0]).as_deref(),
        Some("Fallback")
    );
    assert_eq!(state.direct_text_content(&world, titles[1]).as_deref(), Some("Ready"));
    drop(state);
    ui_paint_system(&mut world);
    assert!(!world.resource::<UIDrawList>().text_instances.is_empty());
}

pub(super) fn slots() {
    let markup = r#"<!DOCTYPE html><html><head><acacia-component name="x-card"><header><slot name="heading"><label>Fallback</label></slot></header><section><slot></slot></section></acacia-component></head><body><x-card><p id="body">Body</p><h1 slot="heading" id="heading">Heading</h1></x-card></body></html>"#;
    let (world, entity) = input_canvas(markup, 200, 100);
    let state = canvas(&world, entity);
    let heading = state.query_selector(&world, "header > h1").unwrap();
    let body = state.query_selector(&world, "section > p").unwrap();
    assert_eq!(state.direct_text_content(&world, heading).as_deref(), Some("Heading"));
    assert_eq!(state.direct_text_content(&world, body).as_deref(), Some("Body"));
    assert!(state.layout_rect(&world, body).unwrap().y >= state.layout_rect(&world, heading).unwrap().y);
}

pub(super) fn bindings() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><body>
<label id="text" acacia-bind-text="text"></label>
<input id="input" acacia-bind-value="input" acacia-bind-readonly="readonly">
<input id="toggle" type="checkbox" acacia-bind-checked="checked" acacia-bind-disabled="!enabled">
<div id="panel" acacia-bind-hidden="!visible" acacia-bind-class="class"></div>
<img id="image" acacia-bind-src="image">
<acacia-list-view id="single" aria-multiselectable="false" acacia-bind-selected-index="index"
  acacia-bind-selected-key="key"></acacia-list-view>
<acacia-list-view id="multiple" aria-multiselectable="true"
  acacia-bind-selected-keys="keys"></acacia-list-view>
</body></html>"#,
    );
    let image = acacia_core::AssetId::new();
    for (name, value) in [
        ("text", UIBindingValue::text("Bound".into())),
        ("input", UIBindingValue::text("Edited".into())),
        ("readonly", UIBindingValue::boolean(true)),
        ("checked", UIBindingValue::boolean(true)),
        ("enabled", UIBindingValue::boolean(false)),
        ("visible", UIBindingValue::boolean(false)),
        ("class", UIBindingValue::text("ready".into())),
        ("image", UIBindingValue::asset(image)),
        ("index", UIBindingValue::integer(3)),
        ("key", UIBindingValue::CollectionKey(UISelectionKey::Integer(42))),
        ("keys", UIBindingValue::CollectionKeys(vec![UISelectionKey::Integer(5)])),
    ] {
        acacia_ui_mount::set_presentation_binding(&mut world, &mut state, UIBindingId::from_name(name), value).unwrap();
        if name == "index" {
            let node = state.query_selector(&world, "#single").unwrap();
            assert_eq!(state.selection_at(&world, node).index, Some(3));
        }
    }
    let node = |id: &str| state.query_selector(&world, &format!("#{id}")).unwrap();
    assert_eq!(
        state.direct_text_content(&world, node("text")).as_deref(),
        Some("Bound")
    );
    assert_eq!(
        state.direct_text_content(&world, node("input")).as_deref(),
        Some("Edited")
    );
    assert!(state.is_checked(&world, node("toggle")));
    assert_eq!(
        state.value_at(&world, node("input"), "readonly").as_deref(),
        Some("true")
    );
    assert!(state.is_disabled(&world, node("toggle")));
    assert!(state.is_hidden_at(&world, node("panel")));
    assert!(
        state
            .classes_at(&world, node("panel"))
            .iter()
            .any(|name| name == "ready")
    );
    assert_eq!(
        state.value_at(&world, node("image"), "src").as_deref(),
        Some(image.to_string().as_str())
    );
    assert_eq!(
        state.selection_at(&world, node("single")).keys,
        [UISelectionKey::Integer(42)]
    );
    assert_eq!(
        state.selection_at(&world, node("multiple")).keys,
        [UISelectionKey::Integer(5)]
    );
    // Verify both directions of `!` and `disabled` inversion, while `hidden`
    // and direct presentation setters stay uninverted (`ENABLED` / `HIDDEN`).
    let (mut inv_world, mut inv) = resolved(
        r#"<!DOCTYPE html><html><body>
<button id="busy-btn" acacia-bind-disabled="busy"></button>
<div id="hid-box" acacia-bind-hidden="hid"></div>
<input id="chk" type="checkbox" acacia-bind-checked="!off">
</body></html>"#,
    );
    for (slot, val) in [("busy", true), ("hid", true), ("off", true)] {
        acacia_ui_mount::set_presentation_binding(
            &mut inv_world,
            &mut inv,
            UIBindingId::from_name(slot),
            UIBindingValue::boolean(val),
        )
        .unwrap();
    }
    let btn = inv.query_selector(&inv_world, "#busy-btn").unwrap();
    let box_node = inv.query_selector(&inv_world, "#hid-box").unwrap();
    let chk = inv.query_selector(&inv_world, "#chk").unwrap();
    assert!(inv.is_disabled(&inv_world, btn));
    assert!(inv.is_hidden_at(&inv_world, box_node));
    assert!(!inv.is_checked(&inv_world, chk));
    for (slot, val) in [("busy", false), ("hid", false), ("off", false)] {
        acacia_ui_mount::set_presentation_binding(
            &mut inv_world,
            &mut inv,
            UIBindingId::from_name(slot),
            UIBindingValue::boolean(val),
        )
        .unwrap();
    }
    assert!(!inv.is_disabled(&inv_world, btn));
    assert!(!inv.is_hidden_at(&inv_world, box_node));
    assert!(inv.is_checked(&inv_world, chk));
    select_options::select_presentation_and_binding_writes_resolve_both_facets_and_refuse_unknown_keys();
    read_only_binding_preserves_copy_and_applies_to_pending_paste();
    inputmode_hints_a_keyboard_without_filtering_typing_or_paste();
    bind_style_drives_layout_geometry();
}

fn bind_style_drives_layout_geometry() {
    use acacia_ui_api::{UICollectionFieldId, UICollectionId};
    use acacia_ui_mount::{UICollectionRecord, replace_presentation_collection, set_presentation_binding};

    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "html, body { margin: 0; padding: 0; width: 400px; height: 200px; }",
        "#bar { width: calc(var(--w, 0) * 1px); height: calc(var(--h, 0) * 1px); }",
        ".row { width: calc(var(--item-w, 0) * 1px); height: 20px; }",
        "</style><template name=\"row\">",
        "<div id=\"row\" class=\"row\" acacia-item-key=\"$key\" ",
        "style=\"--item-w: 0\" acacia-bind-style=\"--item-w: $item.w\"></div>",
        "</template></head><body>",
        "<div id=\"bar\" style=\"--w: 20; --h: 10\" acacia-bind-style=\"--w: width; --h: height\"></div>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let (mut world, entity) = input_canvas(markup, 400, 200);
    let bar = node_index(&world, entity, "#bar");
    let initial = canvas(&world, entity).layout_rect(&world, bar).unwrap();
    assert_eq!([initial.width, initial.height], [20.0, 10.0]);

    let items = UICollectionId::from_name("items");
    let item_w = UICollectionFieldId::from_name("w");
    let row_key = UISelectionKey::Integer(1);
    let apply = |world: &mut World, width: f64, height: f64, row_width: f64| {
        UIDocumentStore::with_instance_mut(world, entity, |world, state| {
            set_presentation_binding(
                world,
                state,
                UIBindingId::from_name("width"),
                UIBindingValue::number(width),
            )
            .unwrap();
            set_presentation_binding(
                world,
                state,
                UIBindingId::from_name("height"),
                UIBindingValue::number(height),
            )
            .unwrap();
            replace_presentation_collection(
                world,
                state,
                items,
                vec![UICollectionRecord::new(
                    row_key.clone(),
                    vec![(item_w, UIBindingValue::number(row_width))],
                )],
            )
            .unwrap();
        })
        .unwrap();
        ui_frame_context_system(world);
        ui_style_resolution_system(world);
        ui_layout_system(world);
    };

    apply(&mut world, 120.0, 35.0, 84.0);
    let state = canvas(&world, entity);
    let list_id = state.element_handle(&world, "list").unwrap();
    let row_handle = state.collection_item_handle(&world, list_id, &row_key, "row").unwrap();
    let row_node = state.resolve(&world, row_handle).unwrap();
    let first_bar = state.layout_rect(&world, bar).unwrap();
    let first_row = state.layout_rect(&world, row_node).unwrap();
    assert_eq!([first_bar.width, first_bar.height], [120.0, 35.0]);
    assert_eq!([first_row.width, first_row.height], [84.0, 20.0]);
    drop(state);

    apply(&mut world, 64.0, 48.0, 156.0);
    let state = canvas(&world, entity);
    let row_handle = state.collection_item_handle(&world, list_id, &row_key, "row").unwrap();
    let row_node = state.resolve(&world, row_handle).unwrap();
    let second_bar = state.layout_rect(&world, bar).unwrap();
    let second_row = state.layout_rect(&world, row_node).unwrap();
    assert_eq!([second_bar.width, second_bar.height], [64.0, 48.0]);
    assert_eq!([second_row.width, second_row.height], [156.0, 20.0]);
}

pub(super) fn input_prompts() {
    use acacia_core::AssetId;
    use acacia_input::{
        ControlPathInterner, InputDeviceId, InputProvider, InputResource, RawInputEvent,
        mapping::{Binding, BindingSource, ControlScheme},
        provider::{InputDeviceDescription, MockProvider},
        raw::TextInputEvent,
    };
    use acacia_ui_paint::UIImageSource;

    struct DualPadProvider {
        inner: MockProvider,
        xbox_glyph: AssetId,
        ps_glyph: AssetId,
    }

    impl InputProvider for DualPadProvider {
        fn poll(
            &mut self,
            events: &mut Vec<RawInputEvent>,
            text_events: &mut Vec<TextInputEvent>,
            controls: &mut ControlPathInterner,
        ) {
            self.inner.poll(events, text_events, controls);
        }
        fn devices(&self) -> &[InputDeviceDescription] {
            self.inner.devices()
        }
        fn display_name(&self, _device_id: InputDeviceId, control: &str) -> Option<std::borrow::Cow<'_, str>> {
            match control {
                "Gamepad/South" => Some(std::borrow::Cow::Borrowed("A")),
                "Gamepad/East" => Some(std::borrow::Cow::Borrowed("Cross")),
                _ => None,
            }
        }
        fn glyph(&self, _device_id: InputDeviceId, control: &str) -> Option<AssetId> {
            match control {
                "Gamepad/South" => Some(self.xbox_glyph),
                "Gamepad/East" => Some(self.ps_glyph),
                _ => None,
            }
        }
        fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
        fn stop_haptics(&mut self, _: InputDeviceId) {}
    }

    let (mut world, entity) = input_canvas(
        r#"<!DOCTYPE html><html><body>
            <kbd id="active" acacia-input-action="UI/Submit"></kbd>
            <kbd id="ps" acacia-input-action="UI/Submit" acacia-input-scheme="PlayStation"></kbd>
            <p>Press <kbd id="plain">Enter</kbd></p>
        </body></html>"#,
        300,
        120,
    );
    let xbox_glyph = AssetId::new();
    let ps_glyph = AssetId::new();
    let mut input = InputResource::new();
    input.enable_ui_actions();
    input.action_maps.schemes = vec![
        ControlScheme {
            name: "Xbox".to_owned(),
            requires: vec!["Gamepad".to_owned()],
            default: true,
        },
        ControlScheme {
            name: "PlayStation".to_owned(),
            requires: vec!["Gamepad".to_owned()],
            default: false,
        },
    ];
    let submit_id = input.action_maps.action_id("UI/Submit").unwrap();
    input.action_maps.maps.get_mut("UI").unwrap().bindings.insert(
        submit_id,
        vec![
            Binding {
                id: Some("xbox".to_owned()),
                source: BindingSource::Simple {
                    path: "Gamepad/South".to_owned(),
                },
                scheme: "Xbox".to_owned(),
                processors: Vec::new(),
                interaction: None,
            },
            Binding {
                id: Some("ps".to_owned()),
                source: BindingSource::Simple {
                    path: "Gamepad/East".to_owned(),
                },
                scheme: "PlayStation".to_owned(),
                processors: Vec::new(),
                interaction: None,
            },
        ],
    );
    input.set_provider(Box::new(DualPadProvider {
        inner: MockProvider::with_devices(vec![InputDeviceDescription {
            id: InputDeviceId(1),
            layout: "Gamepad".into(),
            name: "Gamepad".to_owned(),
            platform_user: None,
            controls: Vec::new(),
        }]),
        xbox_glyph,
        ps_glyph,
    }));
    let user = input.primary_user();
    input.set_scheme(user, "Xbox").unwrap();
    input.poll_tick(0.016).unwrap();
    world.insert_resource(input);

    let mut metrics = acacia_ui_paint::UIImageMetrics::default();
    metrics.replace_resolved(&std::collections::HashMap::from([
        (
            UIImageSource::Asset(xbox_glyph.to_string()),
            acacia_ui_paint::ResolvedUIImage {
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                size_px: [24.0, 24.0],
            },
        ),
        (
            UIImageSource::Asset(ps_glyph.to_string()),
            acacia_ui_paint::ResolvedUIImage {
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                size_px: [32.0, 20.0],
            },
        ),
    ]));
    world.insert_resource(metrics);
    acacia_ui_input::ui_input_prompt_sync_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let active = node_index(&world, entity, "#active");
    let ps = node_index(&world, entity, "#ps");
    let plain = node_index(&world, entity, "#plain");
    let image_of = |kbd: Entity| {
        let children: Vec<Entity> = view.element_children(kbd).collect();
        assert_eq!(children.len(), 1, "a prompt holds one image");
        assert_eq!(view.tag(children[0]), "img");
        children[0]
    };
    let (active_image, ps_image) = (image_of(active), image_of(ps));
    assert_eq!(state.direct_text_content(&world, active), None);
    assert_eq!(state.direct_text_content(&world, ps), None);
    assert_eq!(view.value(active_image, "src"), Some(xbox_glyph.to_string().as_str()));
    assert_eq!(view.value(active_image, "alt"), Some("A"));
    assert_eq!(view.value(ps_image, "src"), Some(ps_glyph.to_string().as_str()));
    assert_eq!(view.value(ps_image, "alt"), Some("Cross"));
    assert_eq!(view.image_source(ps), None);
    assert_eq!(
        state.style(&world, active).display,
        acacia_ui_style::Display::InlineBlock
    );
    assert_eq!(state.style(&world, plain).display, acacia_ui_style::Display::Inline);
    assert_eq!(state.direct_text_content(&world, plain).as_deref(), Some("Enter"));
    assert_eq!(view.element_children(plain).count(), 0);
    assert_eq!(view.value(plain, "data-device-kind"), None);

    let size = |node: Entity| {
        let rect = state.layout_rect(&world, node).unwrap();
        [rect.width, rect.height]
    };
    assert_eq!(size(active), [24.0, 24.0]);
    assert_eq!(size(active_image), [24.0, 24.0]);
    assert_eq!(size(ps), [32.0, 20.0]);
    assert_eq!(size(ps_image), [32.0, 20.0]);
}

pub(super) fn widgets() {
    acacia_ui_input::test_support::panels::tabs_seed_one_selection_and_arrows_wrap_while_tab_visits_only_the_chosen_header();
    acacia_ui_input::test_support::panels::details_summary_activation_and_boolean_binding_share_open_and_focus();
    acacia_ui_input::test_support::panels::tabs_use_only_the_authored_orientation_and_report_accessibility_selection();
    split_views::split_allocates_authored_panes_without_adding_a_document_node();
    split_views::pointer_grab_preserves_its_offset_clamps_and_does_not_collapse_on_release();
    split_views::keyboard_steps_collapse_restore_and_binding_share_the_same_state();
    split_views::vertical_split_orientation_and_actions_are_reported_to_accessibility();
}

/// HTML §4.10.18.3: a `form` attribute names the form a control belongs to
/// wherever the control is written.
fn a_form_attribute_names_the_form_a_control_belongs_to() {
    let (world, entity) = input_canvas(
        concat!(
            r#"<!DOCTYPE html><html><body><form id="a"><input id="inside" form="b"></form>"#,
            r#"<form id="b"></form><input id="outside" form="a"></body></html>"#,
        ),
        200,
        100,
    );
    let [a, b, inside, outside] = ["#a", "#b", "#inside", "#outside"].map(|id| node_index(&world, entity, id));
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    assert_eq!(acacia_ui_mount::systems::controls::form::owner(view, inside), Some(b));
    assert_eq!(acacia_ui_mount::systems::controls::form::owner(view, outside), Some(a));
}
