use super::{samples, *};
use acacia_ui_style::{
    ComputedStyle,
    property::registry::{descriptor_by_name, longhands, shorthand_longhands},
};

pub(super) fn run(executed: &mut BTreeSet<(UiAuthoringEntryKind, String)>) {
    for (name, value) in samples::PROPERTIES {
        declaration(name, value);
        executed.insert((UiAuthoringEntryKind::Property, (*name).to_owned()));
    }
    for (name, value) in samples::SHORTHANDS {
        declaration(name, value);
        executed.insert((UiAuthoringEntryKind::Shorthand, (*name).to_owned()));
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
        executed.insert((UiAuthoringEntryKind::Keyword, (*keyword).to_owned()));
    }
    super::super::a_rule_under_a_container_condition_reads_the_box_the_layout_measured();
    super::super::a_rule_under_a_condition_reaches_only_the_surfaces_that_answer_it();
    super::super::an_element_that_names_a_rule_runs_what_the_rule_says();
    super::super::an_authored_direction_reaches_the_shaper();
    super::super::an_authored_transform_decides_the_text_that_is_shaped();
    super::super::a_transformed_box_is_pointed_at_where_it_is_drawn();
    super::super::a_tilted_box_is_pointed_at_where_its_near_edge_is_drawn();
    super::super::a_box_turned_away_with_its_back_hidden_is_not_pointed_at();
    super::super::the_pointer_stops_at_the_shapes_edge();
    super::super::a_box_that_is_both_filtered_and_masked_runs_the_filter_before_the_mask();
    super::super::a_drop_shadow_lands_beyond_the_subtree_in_its_own_or_the_text_colour();
    super::super::text_shadow::a_blurred_shadow_is_the_drop_shadow_of_a_layer_holding_the_glyphs();
    super::super::a_blended_subtree_is_laid_onto_its_backdrop_after_its_filter();
    super::super::writing_the_start_angle_turns_the_filled_sector();
}

fn declaration(name: &str, value: &str) {
    if name == "content" {
        generated_content(value);
        return;
    }
    let html = format!(
        "<html><head><style>#sample {{ {name}: {value}; }}</style></head><body><div id=\"sample\">Ag</div></body></html>"
    );
    let state = resolved(&html);
    let node = state.dom().query_selector("#sample").unwrap();
    let authored = state.style(node);
    let declarations = acacia_ui_style::specified::presentation_declarations(name, value)
        .unwrap_or_else(|_| panic!("gallery declaration {name}: {value} must parse"));
    let mut expected = ComputedStyle::default();
    for declaration in declarations {
        let computed = declaration
            .value
            .compute(&Default::default(), &Default::default())
            .unwrap();
        let descriptor = acacia_ui_style::property::registry::descriptor_of(&computed.value);
        descriptor.apply(&mut expected, &computed.value);
    }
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

fn generated_content(value: &str) {
    let markup = format!(
        "<html><head><style>#sample::before {{ content: {value}; }}</style></head><body><div id=\"sample\"></div></body></html>"
    );
    let (world, entity) = input_canvas(&markup, 200, 100);
    let state = canvas(&world, entity);
    let node = state.dom().query_selector("#sample").unwrap();
    let generated = state
        .generated
        .get(node, acacia_ui_style::PseudoElement::Before);
    if value == "none" || value == "normal" {
        assert!(generated.is_none());
    } else {
        assert_eq!(
            generated.unwrap().computed_style.content,
            acacia_ui_style::GeneratedContent::Text("mark".into())
        );
    }
}
