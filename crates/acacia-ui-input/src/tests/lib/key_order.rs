//! Keys, text and clicks that arrive in one frame act in the order they
//! arrived, and every press acts once. The backend reports a key's own text
//! just before the key, and the frames here are written in that order.

use crate::test_support::key_order::*;

use super::*;

/// Two fields side by side and a chord that is neither's.
const TWO_FIELDS_AND_A_CHORD: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#first { width: 80px; height: 28px; }
#second { width: 80px; height: 28px; }
#save { width: 40px; height: 28px; }
</style></head><body><input id="first" type="text"></input><input id="second" type="text"></input><div id="save" data-action="save" data-shortcut="ctrl+KeyS"></div></body></html>"#;

const IN_FIRST: [f32; 2] = [20.0, 14.0];
const IN_SECOND: [f32; 2] = [100.0, 14.0];

#[test]
fn text_typed_after_a_click_in_the_same_frame_goes_to_the_clicked_field() {
    let (mut world, entity) = input_canvas(TWO_FIELDS_AND_A_CHORD, 300, 100);
    let first = node_index(&world, entity, "#first");
    let second = node_index(&world, entity, "#second");
    pointer_frame(&mut world, IN_SECOND, &["LeftButton"]);
    pointer_frame(&mut world, IN_SECOND, &[]);

    one_frame(
        &mut world,
        IN_SECOND,
        &[vec![Report::Click(IN_FIRST)], typing("ab")],
    );
    assert_eq!(field_text(&world, entity, first), "ab");
    assert_eq!(field_text(&world, entity, second), "");
}

#[test]
fn text_typed_before_a_click_in_the_same_frame_stays_where_it_was_typed() {
    let (mut world, entity) = input_canvas(TWO_FIELDS_AND_A_CHORD, 300, 100);
    let first = node_index(&world, entity, "#first");
    let second = node_index(&world, entity, "#second");
    pointer_frame(&mut world, IN_FIRST, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIRST, &[]);

    one_frame(
        &mut world,
        IN_FIRST,
        &[typing("ab"), vec![Report::Click(IN_SECOND)], typing("cd")],
    );
    assert_eq!(
        field_text(&world, entity, first),
        "ab",
        "what was typed before the click belongs to the field it was typed in"
    );
    assert_eq!(field_text(&world, entity, second), "cd");
    assert_eq!(canvas(&world, entity).focused_node, Some(second));
}

#[test]
fn a_shortcut_and_a_tab_beside_typing_act_once_each() {
    let (mut world, entity) = input_canvas(TWO_FIELDS_AND_A_CHORD, 300, 100);
    let first = node_index(&world, entity, "#first");
    let second = node_index(&world, entity, "#second");
    let save = node_index(&world, entity, "#save");
    pointer_frame(&mut world, IN_FIRST, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIRST, &[]);

    one_frame(
        &mut world,
        IN_FIRST,
        &[
            typing("ab"),
            chord(&["ControlLeft"], "KeyS"),
            tap("Tab"),
            typing("cd"),
        ],
    );
    assert_eq!(
        commands(&world),
        vec![(entity, save, acacia_ui_api::UiActionId::from_name("save"))],
        "the chord pressed between letters should still ask for its command, once"
    );
    assert_eq!(field_text(&world, entity, first), "ab");
    assert_eq!(field_text(&world, entity, second), "cd");
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(second),
        "one Tab should move focus one field on"
    );
}
