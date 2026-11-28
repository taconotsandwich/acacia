use super::*;

#[test]
fn structural_input_subject_attributes_survive_an_unrelated_subtree_edit() {
    let markup = MARKUP
        .replace(
            "<span>Inspector</span>",
            "<span id=\"reader\">Inspector</span>",
        )
        .replace(
            ".bar:hover",
            "#reader { color:red; } #reader[data-mode=on]:first-child { color:blue; } .bar:hover",
        );
    let (mut world, entity) = fixture_with(&markup, 0);
    let reader = node_index(&world, entity, "#reader");
    let color = canvas(&world, entity).style(reader).color;
    assert_eq!([color.r, color.g, color.b], [1.0, 0.0, 0.0]);
    state_mut(&mut world, entity).set_value_at(reader, "data-mode", "on");
    acacia_ui_mount::replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![record(1)],
    )
    .unwrap();
    settle(&mut world);
    let color = canvas(&world, entity).style(reader).color;
    assert_eq!([color.r, color.g, color.b], [0.0, 0.0, 1.0]);
}
