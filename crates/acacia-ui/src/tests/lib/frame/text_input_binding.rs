// A field keeps what a person typed into it for as long as it holds focus. A
// binding that writes the field meanwhile shows once focus leaves, as a Slint
// field someone typed into takes its bound text again only once nobody is in
// it, so a committed value comes back formatted then rather than under the
// caret.

const BOUND_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#f, #g { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="text" acacia-bind-value="amount"></input><input id="g" type="text"></input></body></html>"#;

/// Inside the second field, which a press takes focus to.
const IN_OTHER_FIELD: [f32; 2] = [20.0, 42.0];

/// Write `text` into the slot the first field binds.
fn bind_amount(world: &mut World, entity: acacia_core::Entity, text: &str) {
    with_canvas_mut(world, entity, |world, state| {
        acacia_ui_mount::set_presentation_binding(
            world,
            state,
            acacia_ui_api::UIBindingId::from_name("amount"),
            acacia_ui_mount::UIBindingValue::text(text.into()),
        )
        .unwrap();
    });
}

#[test]
fn a_typed_field_shows_its_binding_once_it_loses_focus() {
    let (mut world, entity, input) = field_holding(BOUND_DOC, "2.5");
    bind_amount(&mut world, entity, "2.500");
    assert_eq!(canvas(&world, entity).focused_node, Some(input));
    assert_eq!(
        field_text(&world, entity, input),
        "2.5",
        "what was typed stays while the field holds focus"
    );
    pointer_frame(&mut world, IN_OTHER_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_OTHER_FIELD, &[]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(node_index(&world, entity, "#g"))
    );
    assert_eq!(
        field_text(&world, entity, input),
        "2.500",
        "the binding shows once focus leaves"
    );
}

#[test]
fn a_focused_field_nobody_typed_into_shows_its_binding_at_once() {
    let (mut world, entity, input) = seeded_field(BOUND_DOC, "1");
    assert_eq!(canvas(&world, entity).focused_node, Some(input));
    bind_amount(&mut world, entity, "7");
    assert_eq!(field_text(&world, entity, input), "7");
}
