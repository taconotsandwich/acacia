use super::{samples, *};
use acacia_ui_style::{
    ComputedStyle,
    property::registry::{descriptor_by_name, longhands, shorthand_longhands},
};

pub(super) fn run(executed: &mut BTreeSet<(UIAuthoringEntryKind, String)>) {
    for (name, value) in samples::PROPERTIES {
        declaration(name, value);
        executed.insert((UIAuthoringEntryKind::Property, (*name).to_owned()));
    }
    for (name, value) in samples::SHORTHANDS {
        declaration(name, value);
        executed.insert((UIAuthoringEntryKind::Shorthand, (*name).to_owned()));
    }
    for keyword in samples::KEYWORDS {
        let properties: Vec<_> = longhands()
            .iter()
            .filter(|row| row.keywords().contains(keyword))
            .collect();
        assert!(
            !properties.is_empty(),
            "keyword {keyword} needs an authored declaration"
        );
        for row in properties {
            declaration(row.name(), keyword);
        }
        executed.insert((UIAuthoringEntryKind::Keyword, (*keyword).to_owned()));
    }
    super::super::a_rule_under_a_container_condition_reads_the_box_the_layout_measured();
    super::super::a_rule_under_a_condition_reaches_only_the_surfaces_that_answer_it();
    super::super::an_authored_direction_reaches_the_shaper();
    super::super::an_authored_transform_decides_the_text_that_is_shaped();
    super::super::text_rendering_selects_sdf_for_geometric_precision_and_world_space();
    super::super::a_transformed_box_is_pointed_at_where_it_is_drawn();
    super::super::a_tilted_box_is_pointed_at_where_its_near_edge_is_drawn();
    super::super::perspective_origin_shifts_the_projected_near_edge();
    super::super::a_box_turned_away_with_its_back_hidden_is_not_pointed_at();
    super::super::the_pointer_stops_at_the_shapes_edge();
    acacia_ui_draw::test_support::hit_test_alpha::the_pointer_passes_through_an_image_where_it_is_clearer_than_asked();
    acacia_ui_draw::test_support::hit_test_alpha::the_alpha_is_read_through_the_fit_and_the_transform();
    super::super::a_box_that_is_both_filtered_and_masked_runs_the_filter_before_the_mask();
    super::super::a_drop_shadow_lands_beyond_the_subtree_in_its_own_or_the_text_colour();
    acacia_ui_draw::test_support::text_stroke::a_stroke_paints_over_every_fill_and_reaches_past_it();
    acacia_ui_draw::test_support::text_shadow::a_shadow_is_every_glyph_again_moved_and_drawn_first();
    super::super::text_shadow::a_blurred_shadow_is_the_drop_shadow_of_a_layer_holding_the_glyphs();
    acacia_ui_draw::test_support::text_shadow::a_transparent_blurred_shadow_casts_through_a_shadow_only_layer();
    acacia_ui_mount::test_support::systems::text_fit::a_fitted_line_takes_the_largest_size_that_fits_its_box();
    use acacia_ui_mount::test_support::systems::motion_events;
    motion_events::an_element_that_names_a_rule_compiles_tracks_through_the_motion_port();
    motion_events::listener_delivery_and_suppression();
    acacia_ui_input::test_support::a_box_that_contains_its_overscroll_ends_the_scroll_at_itself();
    acacia_ui_input::test_support::a_pan_is_confined_to_the_axis_the_element_permits();
    super::super::a_blended_subtree_is_laid_onto_its_backdrop_after_its_filter();
    super::super::writing_the_start_angle_turns_the_filled_sector();
}

fn declaration(name: &str, value: &str) {
    if name == "content" {
        generated_content(value);
        return;
    }
    let companion = match name {
        "border-top-width"
        | "border-right-width"
        | "border-bottom-width"
        | "border-left-width"
        | "border-width"
        | "border-inline-width"
        | "border-inline-start-width"
        | "border-inline-end-width"
        | "border-block-width"
        | "border-block-start-width"
        | "border-block-end-width" => "border-style: solid; ",
        "outline-width" => "outline-style: solid; ",
        _ => "",
    };
    let html = format!(
        "<!DOCTYPE html><html><head><style>#sample {{ {companion}{name}: {value}; }}</style></head><body><div id=\"sample\">Ag</div></body></html>"
    );
    let state = resolved(&html);
    let node = state.dom().query_selector("#sample").unwrap();
    let authored = state.style(node);
    let (declarations, diagnostics) = acacia_ui_style::parse_inline_style_with_diagnostics(&format!("{name}: {value}"));
    assert!(
        diagnostics.is_empty() && !declarations.is_empty(),
        "gallery declaration {name}: {value} must parse: {diagnostics:?}"
    );
    let (companions, _) = acacia_ui_style::parse_inline_style_with_diagnostics(companion);
    let mut expected = ComputedStyle::default();
    for declaration in companions.into_iter().chain(declarations) {
        let computed = declaration
            .value
            .compute(&Default::default(), &Default::default())
            .unwrap();
        let descriptor = acacia_ui_style::property::registry::descriptor_of(&computed.value);
        descriptor.apply(&mut expected, &computed.value);
    }
    settle_line_widths(&mut expected);
    if let Some(descriptor) = descriptor_by_name(name) {
        assert!(
            !descriptor.changed(&expected, authored),
            "authored {name}: {value} did not reach mounted style"
        );
    } else {
        let expanded = shorthand_longhands(name);
        assert!(!expanded.is_empty());
        for id in expanded {
            let descriptor = acacia_ui_style::property::registry::descriptor(id).unwrap();
            assert!(
                !descriptor.changed(&expected, authored),
                "authored {name}: {value} lost {}",
                descriptor.name()
            );
        }
    }
}

/// A border side's computed width is zero where its style draws nothing (CSS
/// Backgrounds 3 § 3.3), and so is the outline's (CSS Basic UI 4 § 3.2): the
/// width an author wrote, or the initial `medium`, takes no space until a
/// style draws it.
fn settle_line_widths(style: &mut ComputedStyle) {
    let sides = [
        (style.border_style.top, &mut style.border_width.top),
        (style.border_style.right, &mut style.border_width.right),
        (style.border_style.bottom, &mut style.border_width.bottom),
        (style.border_style.left, &mut style.border_width.left),
    ];
    for (side_style, width) in sides {
        if !side_style.draws() {
            *width = acacia_ui_style::LengthPercentage::Px(0.0);
        }
    }
    if !style.outline_style.draws() {
        style.outline_width = 0.0;
    }
}

fn generated_content(value: &str) {
    let markup = format!(
        "<!DOCTYPE html><html><head><style>#sample::before {{ content: {value}; }}</style></head><body><div id=\"sample\"></div></body></html>"
    );
    let (world, entity) = input_canvas(&markup, 200, 100);
    let state = canvas(&world, entity);
    let node = state.dom().query_selector("#sample").unwrap();
    let generated = state.generated.get(node, acacia_ui_style::PseudoElement::Before);
    if value == "none" || value == "normal" {
        assert!(generated.is_none());
    } else {
        assert_eq!(
            generated.unwrap().computed_style.content,
            acacia_ui_style::GeneratedContent::Text("mark".into())
        );
    }
}
