// -----------------------------------------------------------------------
// The states a running interface is in, as the mounted tree answers them
// -----------------------------------------------------------------------
//
// A presentation state is a question about the document as it is right now, so
// each of these drives the runtime into the state and reads back the style the
// rules gave it. The invalidation is half the point: a state that changes
// without a restyle is a rule that stopped being true and kept painting.

pub fn focus_from_the_pointer_is_advertised_only_by_a_control_that_takes_typing() {
    // The advertised rule is written after the plain one and weighs the same,
    // so whichever colour shows says which of the two states the control is in.
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 80px; height: 24px; color: #ff0000; }
#s { width: 80px; height: 24px; color: #ff0000; }
#f:focus { color: #0000ff; }
#s:focus { color: #0000ff; }
#f:focus-visible { color: #00ff00; }
#s:focus-visible { color: #00ff00; }
</style></head><body><input id="f"><input id="s" type="range"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let field = node_index(&world, entity, "#f");
    let slider = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [20.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 12.0], &[]);
    assert!(
        is_green(&canvas(&world, entity).style(&world, field)),
        "a control that takes typing advertises its focus however it arrived"
    );

    pointer_frame(&mut world, [100.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [100.0, 12.0], &[]);
    let styles = canvas(&world, entity);
    assert!(
        styles.style(&world, slider).color.b() > 0.99,
        "a control the pointer focused holds the focus without advertising it"
    );
    assert!(
        is_red(&styles.style(&world, field)),
        "the control that lost the focus stopped advertising it"
    );
}

pub fn focus_within_is_answered_by_every_element_the_focus_is_inside() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#wrap { width: 100px; height: 24px; color: #ff0000; }
#f { width: 80px; height: 24px; }
#away { width: 60px; height: 24px; }
#wrap:focus-within { color: #00ff00; }
</style></head><body><div id="wrap"><input id="f"></input></div><div id="away" tabindex="-1"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let wrap = node_index(&world, entity, "#wrap");
    assert!(is_red(&canvas(&world, entity).style(&world, wrap)));

    pointer_frame(&mut world, [20.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [20.0, 12.0], &[]);
    assert!(
        is_green(&canvas(&world, entity).style(&world, wrap)),
        "the focus is inside the wrapper"
    );

    // A press moves focus only to what takes it, as in Slint.
    pointer_frame(&mut world, [130.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [130.0, 12.0], &[]);
    assert!(
        is_red(&canvas(&world, entity).style(&world, wrap)),
        "focus left the wrapper, so the wrapper restyled"
    );
}
