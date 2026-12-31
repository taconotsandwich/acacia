// -----------------------------------------------------------------------
// The typed value facets: number, checked, enabled, visible
// -----------------------------------------------------------------------

/// A slider's number is its value in its own range: a write past an end lands
/// on that end rather than being refused, which is what a drag does too.
#[test]
fn a_number_is_a_sliders_value_inside_its_authored_range() {
    let (mut world, mut state) = controls_state();
    let volume = handle(&world, &state, "volume");

    assert_eq!(presentation_number(&world, &state, volume), Ok(4.0));
    assert_eq!(
        set_presentation_number(&mut world, &mut state, volume, 7.0),
        Ok(true)
    );
    assert_eq!(presentation_number(&world, &state, volume), Ok(7.0));
    assert_eq!(
        set_presentation_number(&mut world, &mut state, volume, 7.0),
        Ok(false)
    );
    assert_eq!(
        set_presentation_number(&mut world, &mut state, volume, 99.0),
        Ok(true)
    );
    assert_eq!(presentation_number(&world, &state, volume), Ok(10.0));
}

/// A value that is not a number is refused before anything is stored: the
/// slider keeps what it held.
#[test]
fn a_number_write_refuses_what_is_not_a_number() {
    let (mut world, mut state) = controls_state();
    let volume = handle(&world, &state, "volume");

    assert_eq!(
        set_presentation_number(&mut world, &mut state, volume, f64::NAN),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        set_presentation_number(&mut world, &mut state, volume, f64::INFINITY),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(presentation_number(&world, &state, volume), Ok(4.0));
}

/// A facet an element does not offer is refused in the terms of what was
/// asked: reading it is the wrong kind of value, writing it is a property that
/// is not writable.
#[test]
fn a_facet_an_element_does_not_offer_is_refused_in_both_directions() {
    let (mut world, mut state) = controls_state();
    let plain = handle(&world, &state, "plain");
    let switch = handle(&world, &state, "switch");
    let volume = handle(&world, &state, "volume");

    assert_eq!(
        presentation_number(&world, &state, plain),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        set_presentation_number(&mut world, &mut state, plain, 1.0),
        Err(UICommandError::PropertyNotWritable)
    );
    assert_eq!(
        presentation_checked(&world, &state, volume),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        set_presentation_checked(&mut world, &mut state, volume, true),
        Err(UICommandError::PropertyNotWritable)
    );
    assert_eq!(
        presentation_number(&world, &state, switch),
        Err(UICommandError::WrongValueKind)
    );
}

/// The checked state a script writes is the one the native path flips, so a
/// `:checked` rule applies to both the same way.
#[test]
fn checked_is_the_two_state_controls_own_state() {
    let (mut world, mut state) = controls_state();
    let switch = handle(&world, &state, "switch");
    let switch_node = node(&world, &state, "switch");
    state.clear_dirty(&mut world, switch_node, acacia_ui_layout::DirtyFlags::all());

    assert_eq!(presentation_checked(&world, &state, switch), Ok(false));
    assert_eq!(
        set_presentation_checked(&mut world, &mut state, switch, true),
        Ok(true)
    );
    assert_eq!(presentation_checked(&world, &state, switch), Ok(true));
    assert!(
        state.is_checked(&world, switch_node),
        "the mounted control holds it"
    );
    assert!(
        world
            .get::<crate::components::UILayoutState>(switch_node)
            .unwrap()
            .dirty()
            .contains(
                acacia_ui_layout::DirtyFlags::STYLE_DIRTY | acacia_ui_layout::DirtyFlags::PAINT_DIRTY
            )
    );

    assert_eq!(
        set_presentation_checked(&mut world, &mut state, switch, true),
        Ok(false),
        "writing what it already holds changes nothing"
    );
}

/// What the author wrote is where the mounted enabled state starts; a write
/// shadows it without rewriting the document.
#[test]
fn enabled_starts_from_what_the_author_wrote() {
    let (mut world, mut state) = controls_state();
    let go = handle(&world, &state, "go");
    let plain = handle(&world, &state, "plain");
    let go_node = node(&world, &state, "go");

    assert_eq!(presentation_enabled(&world, &state, go), Ok(false));
    assert_eq!(presentation_enabled(&world, &state, plain), Ok(true));

    assert_eq!(
        set_presentation_enabled(&mut world, &mut state, go, true),
        Ok(true)
    );
    assert_eq!(presentation_enabled(&world, &state, go), Ok(true));
    assert!(!state.is_disabled(&world, go_node));
    assert_eq!(
        set_presentation_enabled(&mut world, &mut state, go, true),
        Ok(false),
        "writing what it already holds changes nothing"
    );
    assert_eq!(
        world.get::<UIElement>(go_node).unwrap().authored_attribute("disabled"),
        Some("true"),
        "the authored attribute is never rewritten"
    );

    assert_eq!(
        set_presentation_enabled(&mut world, &mut state, plain, false),
        Ok(true),
        "any element can be disabled, not only a control"
    );
}

/// The hidden facet drives the HTML `hidden` attribute, so a write and the
/// read after it agree. What hiding costs the frame is proved where styles
/// resolve.
#[test]
fn hidden_drives_the_html_hidden_attribute() {
    let (mut world, mut state) = controls_state();
    let plain = handle(&world, &state, "plain");
    let plain_node = node(&world, &state, "plain");

    assert_eq!(presentation_hidden(&world, &state, plain), Ok(false));
    assert_eq!(
        set_presentation_hidden(&mut world, &mut state, plain, true),
        Ok(true)
    );
    assert_eq!(presentation_hidden(&world, &state, plain), Ok(true));
    assert!(state.is_hidden_at(&world, plain_node));
    assert!(
        world
            .get::<crate::components::UILayoutState>(plain_node)
            .unwrap()
            .dirty()
            .contains(acacia_ui_layout::DirtyFlags::STYLE_DIRTY)
    );
    assert_eq!(
        set_presentation_hidden(&mut world, &mut state, plain, true),
        Ok(false),
        "writing what it already holds changes nothing"
    );
    assert_eq!(
        set_presentation_hidden(&mut world, &mut state, plain, false),
        Ok(true)
    );
    assert_eq!(presentation_hidden(&world, &state, plain), Ok(false));
}
