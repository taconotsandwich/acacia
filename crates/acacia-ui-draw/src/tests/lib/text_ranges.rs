//! What a text field draws for the runs a script puts classes on: each run in
//! its class's colour, weight and decoration, the rest as the field has it.

use std::ops::Range;

use acacia_ui_api::UiCommandError;

use super::*;
use acacia_ui_mount::test_support::take_counters;

const DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 300px; height: 40px; font-size: 24px; color: #ff0000; }
.green { color: #00ff00; }
.teal { color: #00ffff; }
.bold { font-weight: 700; }
.typo { text-decoration: underline #0000ff; }
</style></head><body><input id="f" type="text" value="abcd"></input></body></html>"#;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const TEAL: [f32; 4] = [0.0, 1.0, 1.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

fn field() -> (World, acacia_core::Entity, u32) {
    let (mut world, entity) = input_canvas(DOC, 400, 100);
    placeholder_frame(&mut world);
    let input = node_index(&world, entity, "#f");
    assert_eq!(
        canvas(&world, entity).direct_text_content(input).as_deref(),
        Some("abcd")
    );
    (world, entity, input)
}

/// Put `ranges` on the field, then run one frame and say what that frame
/// shaped.
fn put(
    world: &mut World,
    entity: acacia_core::Entity,
    ranges: &[(Range<usize>, &str)],
) -> Result<u64, UiCommandError> {
    let state = world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap();
    let target = state.element_handle("f").unwrap();
    acacia_ui_mount::set_presentation_text_ranges(state, target, ranges)?;
    take_counters();
    placeholder_frame(world);
    Ok(take_counters().get("ui.shape").copied().unwrap_or(0))
}

fn glyph_colors(world: &World, entity: acacia_core::Entity, input: u32) -> Vec<[f32; 4]> {
    canvas(world, entity)
        .geometry_cache
        .get(input)
        .expect("the field paints")
        .text
        .iter()
        .map(|glyph| glyph.color)
        .collect()
}

fn glyph_advances(world: &World, entity: acacia_core::Entity, input: u32) -> Vec<f32> {
    let state = canvas(world, entity);
    state.shaped_text[&input].lines[0]
        .glyphs
        .iter()
        .map(|glyph| glyph.advance_width)
        .collect()
}

#[test]
fn a_range_paints_its_glyphs_in_its_class_colour() {
    let (mut world, entity, input) = field();
    assert_eq!(glyph_colors(&world, entity, input), [RED; 4]);

    put(&mut world, entity, &[(1..3, "green")]).unwrap();
    assert_eq!(
        glyph_colors(&world, entity, input),
        [RED, GREEN, GREEN, RED]
    );

    put(&mut world, entity, &[]).unwrap();
    assert_eq!(
        glyph_colors(&world, entity, input),
        [RED; 4],
        "an empty list takes every range off"
    );
}

#[test]
fn a_range_weight_reshapes_its_glyphs_and_a_colour_only_repaints() {
    let (mut world, entity, input) = field();
    let regular = glyph_advances(&world, entity, input);

    let shaped = put(&mut world, entity, &[(0..2, "bold")]).unwrap();
    assert!(shaped > 0, "a weight is shaped");
    let bold = glyph_advances(&world, entity, input);
    assert!(
        bold[0] + bold[1] > regular[0] + regular[1],
        "the bold run is wider: {bold:?} against {regular:?}"
    );
    assert_eq!(bold[2..], regular[2..], "the rest shapes as it did");

    put(&mut world, entity, &[(0..2, "green")]).unwrap();
    assert_eq!(
        put(&mut world, entity, &[(0..2, "teal")]),
        Ok(0),
        "a class that changes only the colour keeps the shape"
    );
    assert_eq!(glyph_colors(&world, entity, input), [TEAL, TEAL, RED, RED]);
}

#[test]
fn a_range_decoration_draws_under_its_run_only() {
    let (mut world, entity, input) = field();
    put(&mut world, entity, &[(2..4, "typo")]).unwrap();

    let advances = glyph_advances(&world, entity, input);
    let state = canvas(&world, entity);
    let geo = state.geometry_cache.get(input).expect("the field paints");
    let rules: Vec<_> = geo.rects.iter().filter(|rect| rect.color == BLUE).collect();
    assert_eq!(rules.len(), 1, "one underline for the one run: {rules:?}");
    let rule = rules[0];
    assert!(
        (rule.size[0] - (advances[2] + advances[3])).abs() < 0.5,
        "the rule is as wide as the run: {rule:?} against {advances:?}"
    );
    assert!(
        rule.position[0] > geo.text[1].position[0],
        "the rule starts past the glyphs before the run: {rule:?}"
    );
    drop(state);
    assert_eq!(
        glyph_colors(&world, entity, input),
        [RED; 4],
        "a class without a colour keeps the field's"
    );
}
