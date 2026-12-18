//! What a focused field draws for the run it has selected: the glyphs of that
//! run in the colour `::selection` declared, the rest in the field's own, and
//! a text shadow cast as the run's colour lets it be cast.

use super::*;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// A field reading `hello` in red under `css`, whose `::selection` rule is
/// `selection`.
fn field_doc(css: &str, selection: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }}
#f {{ width: 240px; height: 28px; color: #ff0000; {css} }}
#f::selection {{ {selection} }}
</style></head><body><input id="f" type="text" value="hello"></input></body></html>"#
    )
}

/// Paint `doc` with its field focused and `anchor..focus` selected in it, or
/// with the field left unfocused when `focused` is false.
fn selected_field(doc: &str, focused: bool, anchor: usize, focus: usize) -> (World, acacia_core::Entity, u32) {
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let input = node_index(&world, entity, "#f");
    {
        let state = world.resource_mut::<UIDocumentStore>().get_mut(entity).unwrap();
        let field = state.element_handle("f").unwrap();
        if focused {
            assert!(acacia_ui_mount::try_presentation_focus(state, None, entity, field).unwrap());
        }
        acacia_ui_mount::set_presentation_text_selection(state, field, anchor, focus).unwrap();
    }
    placeholder_frame(&mut world);
    (world, entity, input)
}

fn glyph_colors(world: &World, entity: acacia_core::Entity, input: u32) -> Vec<[f32; 4]> {
    node_glyphs(world, entity, input)
        .iter()
        .map(|glyph| glyph.color)
        .collect()
}

#[test]
fn only_the_glyphs_of_the_selected_run_take_the_selection_colour() {
    let doc = field_doc("", "color: #0000ff;");
    let (world, entity, input) = selected_field(&doc, true, 3, 5);
    assert_eq!(
        glyph_colors(&world, entity, input),
        [RED, RED, RED, BLUE, BLUE],
        "`lo` is selected and `hel` is not"
    );
}

/// A field shows its selection only while it holds focus, so a field that
/// lost it draws every glyph in its own colour.
#[test]
fn a_field_without_focus_draws_its_selection_in_the_field_colour() {
    let doc = field_doc("", "color: #0000ff;");
    let (world, entity, input) = selected_field(&doc, false, 3, 5);
    assert_eq!(glyph_colors(&world, entity, input), [RED; 5]);
}

/// A blurred text shadow is the drop shadow of the glyphs only while every
/// glyph is opaque. A translucent selected run would fade a shadow cast from
/// it, so the shadow is cast from opaque copies in a layer of its own instead.
#[test]
fn a_translucent_selected_run_casts_its_shadow_from_a_shadow_only_layer() {
    let doc = field_doc("text-shadow: 2px 2px 4px #000000;", "color: rgba(0, 0, 255, 0.5);");
    let shadow_only = |focused: bool| {
        let (world, entity, input) = selected_field(&doc, focused, 3, 5);
        let state = canvas(&world, entity);
        let geo = state.geometry_cache.get(input).expect("the field paints");
        assert_eq!(geo.text_effects.len(), 1, "one shadow: {:?}", geo.text_effects);
        geo.text_effects[0].shadow_only
    };
    assert!(
        shadow_only(true),
        "the half-transparent selected run is cast from opaque copies"
    );
    assert!(
        !shadow_only(false),
        "an unfocused field draws opaque glyphs, which cast their own drop shadow"
    );
}
