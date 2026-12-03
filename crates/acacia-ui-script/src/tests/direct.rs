// -----------------------------------------------------------------------
// Direct execution: one batch in, one owned answer out
// -----------------------------------------------------------------------

/// A label holding text and a box painted with a two-stop gradient.
const PAINTED: &str = concat!(
    r#"<html><head><style>"#,
    r#"#swatch { width: 10px; height: 10px; "#,
    r#"background-image: linear-gradient(0.5rad, red, black 80%); }"#,
    r#"</style></head><body>"#,
    r#"<label id="note">old</label><div id="swatch"></div>"#,
    r#"</body></html>"#,
);

/// The property value one direct read of `property` on `element` answers,
/// with the answer it lives in.
fn direct_read(world: &World, element: UiElementId, property: UiPropertyId) -> (Vec<u8>, UiPropertyValueData) {
    let read = batch(|_| {
        vec![UiPresentationCommandData::TryGet(UiCommandTargetProperty {
            command: UiCommandId::new(1),
            element,
            property,
        })]
    });
    let answer = execute_presentation_message(world, &read).expect("the batch decodes");
    let message = UiMessage::parse(&answer).expect("the answer is a message");
    let root: UiDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    assert_eq!(result.command, UiCommandId::new(1));
    let acacia_ui_api::UiCommandResultValueData::Property(value) = result.value.data().expect("a value decodes") else {
        panic!("a property read answers a property value");
    };
    let value = value.data().expect("a property decodes");
    (answer, value)
}

#[test]
fn a_direct_answer_owns_the_text_it_carries() {
    let (world, canvas) = world(PAINTED);
    let note = element(&world, canvas, "note");

    let (answer, value) = direct_read(&world, note, UiPropertyId::TEXT);
    let UiPropertyValueData::String(text) = value else {
        panic!("text reads as a string");
    };
    let message = UiMessage::parse(&answer).expect("the answer is a message");
    assert_eq!(
        message.string(text),
        Ok("old"),
        "the text is in the answer itself, not in the arena the command ran with"
    );
}

#[test]
fn a_direct_answer_owns_the_stops_of_the_gradient_it_carries() {
    let (world, canvas) = world(PAINTED);
    let swatch = element(&world, canvas, "swatch");
    let background =
        acacia_ui_style::longhand_id("background-image").expect("background-image is a canonical longhand");

    let (answer, value) = direct_read(&world, swatch, background);
    let UiPropertyValueData::Gradient(gradient) = value else {
        panic!("a gradient background reads as a gradient, got {value:?}");
    };
    let message = UiMessage::parse(&answer).expect("the answer is a message");
    let stops: Vec<UiGradientStop> = message
        .list(gradient.stops)
        .expect("the stops are in the answer itself");
    assert_eq!(stops.len(), 2);
    assert_eq!(stops[0].color, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(stops[1].color, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(
        stops[1].position.get(),
        Some(acacia_ui_api::UiLengthPercentage::percent(80.0))
    );
}
