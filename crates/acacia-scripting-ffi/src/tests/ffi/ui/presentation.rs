//! The presentation surface's style and custom-state entry points.
//!
//! Every write here is canonical typed data: the caller hands over one encoded
//! `UiStyleValue` and the arena its references point into, and the longhand's
//! own registry row decides what it accepts. No CSS text crosses the boundary.

use super::*;

/// A canonical value encoded the way a caller hands one across the boundary.
fn encoded_style_value(value: acacia_ui::UiStyleValue) -> Vec<u8> {
    use acacia_ui::AbiType;
    let mut bytes = vec![0u8; acacia_ui::UiStyleValue::ABI_SIZE as usize];
    value.abi_write(&mut bytes);
    bytes
}

/// A canonical keyword value, named the way the registry spells it.
fn keyword_style_value(spelling: &str) -> Vec<u8> {
    encoded_style_value(acacia_ui::UiStyleValue::new(
        acacia_ui::UiStyleValueData::Keyword(acacia_ui::keyword_identity(spelling)),
    ))
}

#[test]
fn presentation_style_writes_longhands_and_refuses_every_other_identifier() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);
    let (canvas, _, _) = mount_test_document(&mut world);
    let canvas = FfiEntity::from(canvas);
    let element = b"panel";
    let missing = b"missing";
    let value = keyword_style_value("none");
    let display = acacia_ui::longhand_id("display")
        .expect("display is a canonical longhand")
        .get();

    let set_style = |element: &[u8], property: u32, value: &[u8]| unsafe {
        acacia_ui_presentation_set_style(
            canvas,
            element.as_ptr(),
            element.len() as i32,
            property,
            value.as_ptr(),
            value.len() as i32,
            core::ptr::null(),
            0,
        )
    };
    // A typed write carries no CSS text, so what the element holds is the
    // parsed value the registry read, not a string to reparse.
    let stored_display = |world: &World| {
        let store = world.resource::<acacia_ui::UiDocumentStore>();
        let state = store.get(acacia_core::Entity::from(canvas)).unwrap();
        let panel = state.dom().query_selector("#panel").unwrap();
        let longhand =
            acacia_ui::longhand_id("display").expect("`display` is a canonical longhand");
        state
            .view()
            .presentation(panel)
            .iter()
            .find(|declaration| declaration.longhand() == Some(longhand))
            .and_then(|declaration| declaration.parsed().cloned())
    };

    assert_eq!(set_style(element, display, &value), StatusCode::Ok);
    let written = stored_display(&world);
    assert!(written.is_some(), "a served write stores what it parsed to");
    // Shorthands never receive an identifier, so no number a caller can pass
    // names one; an identifier that is no longhand is an invalid argument,
    // which stays distinct from an element the document does not have.
    assert_eq!(set_style(element, 0, &value), StatusCode::InvalidArgument);
    assert_eq!(
        set_style(element, u32::MAX, &value),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        set_style(missing, display, &value),
        StatusCode::InvalidHandle
    );
    // A keyword the longhand does not take is refused here, not stored and
    // dropped later by the cascade -- and so is a payload of the wrong kind.
    assert_eq!(
        set_style(element, display, &keyword_style_value("wiggle")),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        set_style(
            element,
            display,
            &encoded_style_value(acacia_ui::UiStyleValue::new(
                acacia_ui::UiStyleValueData::Number(1.0)
            ))
        ),
        StatusCode::InvalidArgument
    );
    // Bytes that decode to no value at all never reach the registry.
    assert_eq!(
        set_style(element, display, b"none"),
        StatusCode::InvalidArgument
    );

    assert_eq!(
        stored_display(&world),
        written,
        "a refused write leaves the stored override alone"
    );
    clear_world_ptr();
}

/// A cleared longhand is gone from the element's overrides, and clearing one
/// nothing wrote is not an error: the element already has what was asked for.
#[test]
fn presentation_clearing_a_style_hands_the_longhand_back_to_the_cascade() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);
    let (canvas, _, _) = mount_test_document(&mut world);
    let canvas = FfiEntity::from(canvas);
    let element = b"panel";
    let missing = b"missing";
    let display = acacia_ui::longhand_id("display")
        .expect("display is a canonical longhand")
        .get();
    let value = keyword_style_value("none");

    assert_eq!(
        unsafe {
            acacia_ui_presentation_set_style(
                canvas,
                element.as_ptr(),
                element.len() as i32,
                display,
                value.as_ptr(),
                value.len() as i32,
                core::ptr::null(),
                0,
            )
        },
        StatusCode::Ok
    );
    let clear = |element: &[u8], property: u32| unsafe {
        acacia_ui_presentation_clear_style(canvas, element.as_ptr(), element.len() as i32, property)
    };
    assert_eq!(clear(element, display), StatusCode::Ok);
    assert_eq!(clear(element, display), StatusCode::Ok);
    assert_eq!(clear(element, 0), StatusCode::InvalidArgument);
    assert_eq!(clear(missing, display), StatusCode::InvalidHandle);

    let store = world.resource::<acacia_ui::UiDocumentStore>();
    let state = store.get(acacia_core::Entity::from(canvas)).unwrap();
    let panel = state.dom().query_selector("#panel").unwrap();
    let display = acacia_ui::longhand_id("display").expect("`display` is a canonical longhand");
    assert!(
        state
            .view()
            .presentation(panel)
            .iter()
            .all(|declaration| declaration.longhand() != Some(display)),
        "a cleared longhand leaves no override behind"
    );
    clear_world_ptr();
}

/// A custom state is carried by name across the boundary and read back by the
/// same name. A name nothing has set is a state no element has, and reading it
/// does not bring it into being.
#[test]
fn presentation_custom_states_travel_by_name_in_both_directions() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);
    let (canvas, _, _) = mount_test_document(&mut world);
    let canvas = FfiEntity::from(canvas);
    let element = b"panel";
    let missing = b"missing";
    let expanded = b"expanded";

    let set_state = |element: &[u8], enabled: u8| unsafe {
        acacia_ui_presentation_set_state(
            canvas,
            element.as_ptr(),
            element.len() as i32,
            expanded.as_ptr(),
            expanded.len() as i32,
            enabled,
        )
    };
    let get_state = |element: &[u8], name: &[u8]| {
        let mut enabled = u8::MAX;
        let status = unsafe {
            acacia_ui_presentation_get_state(
                canvas,
                element.as_ptr(),
                element.len() as i32,
                name.as_ptr(),
                name.len() as i32,
                &mut enabled,
            )
        };
        (status, enabled)
    };

    assert_eq!(get_state(element, expanded), (StatusCode::Ok, 0));
    assert_eq!(set_state(element, 1), StatusCode::Ok);
    assert_eq!(get_state(element, expanded), (StatusCode::Ok, 1));
    assert_eq!(set_state(element, 0), StatusCode::Ok);
    assert_eq!(get_state(element, expanded), (StatusCode::Ok, 0));
    // A name never set is a state nothing has, not a refusal.
    assert_eq!(get_state(element, b"collapsed"), (StatusCode::Ok, 0));
    assert_eq!(set_state(missing, 1), StatusCode::InvalidHandle);
    assert_eq!(get_state(missing, expanded).0, StatusCode::InvalidHandle);
    // An empty name names no state at all.
    assert_eq!(
        unsafe {
            acacia_ui_presentation_set_state(
                canvas,
                element.as_ptr(),
                element.len() as i32,
                expanded.as_ptr(),
                0,
                1,
            )
        },
        StatusCode::InvalidArgument
    );
    clear_world_ptr();
}
