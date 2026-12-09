//! Which attributes an element may carry, and the event sets `data-on` and
//! `data-on-stop` compile to.

use acacia_ui_api::UiEventId;
use acacia_ui_core::compiled::{CompiledElement, CompiledUiDocument};

use super::{body_children, compile, document, kinds};
use crate::diagnostic::UiCompileErrorKind;

/// The first element under the body.
fn first(document: &CompiledUiDocument) -> &CompiledElement {
    document
        .element(body_children(document)[0])
        .expect("the body's first child is an element")
}

fn attribute_names(document: &CompiledUiDocument) -> Vec<&str> {
    first(document)
        .attributes
        .iter()
        .map(|attribute| document.string(attribute.name))
        .collect()
}

#[test]
fn an_attribute_no_selected_package_declares_is_refused() {
    let errors = compile(&document("", r#"<div aria-bogus="Play" titel="x"></div>"#))
        .expect_err("neither attribute is one the engine reads");

    assert_eq!(
        kinds(&errors),
        [
            UiCompileErrorKind::UnknownAttribute {
                name: "aria-bogus".into()
            },
            UiCompileErrorKind::UnknownAttribute { name: "titel".into() },
        ]
    );
    assert_eq!(errors.errors()[0].kind.rejected_value(), Some("aria-bogus"));
}

#[test]
fn declared_attributes_are_kept_for_the_runtime() {
    let compiled = compile(&document(
        "",
        r#"<div aria-label="Play" popover="auto" acacia-contextmenu="none"></div>"#,
    ))
    .expect("every attribute is declared");

    assert_eq!(
        attribute_names(&compiled),
        ["aria-label", "popover", "acacia-contextmenu"]
    );
}

#[test]
fn author_data_is_kept_for_the_stylesheet() {
    // legacy-rejected-in-test: old data-acacia-id/data-drag/data-drop are plain author data attributes
    let compiled = compile(&document(
        "",
        concat!(
            r#"<div data-role="primary" "#,
            r#"data-acacia-id="old" data-drag="card" data-drop="slot"></div>"#, // legacy-rejected-in-test
        ),
    ))
    .expect("a data- attribute outside the engine's families is the author's");

    assert_eq!(
        attribute_names(&compiled),
        ["data-role", "data-acacia-id", "data-drag", "data-drop"] // legacy-rejected-in-test
    );
    assert!(compiled.local_ids().is_empty());
}

#[test]
fn a_misspelled_engine_data_attribute_is_refused() {
    let errors = compile(&document(
        "",
        r#"<div acacia-bind-txt="name" data-on-stp="click" acacia-name="x" acacia-bogus="1"></div>"#,
    ))
    .expect_err("each one sits in an engine namespace or fails as an unknown attribute");

    let refused: Vec<_> = kinds(&errors)
        .into_iter()
        .map(|kind| match kind {
            UiCompileErrorKind::UnknownAttribute { name } => name,
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(
        refused,
        ["acacia-bind-txt", "data-on-stp", "acacia-name", "acacia-bogus"]
    );
}

#[test]
fn data_on_compiles_to_the_set_of_events_an_element_hears() {
    let compiled = compile(&document(
        "",
        r#"<div data-on="click  drag-over
              transition"></div>"#,
    ))
    .expect("every name is an event");

    let element = first(&compiled);
    assert_eq!(
        element.on_events,
        UiEventId::Click.bit() | UiEventId::DragOver.bit() | UiEventId::Transition.bit()
    );
    assert_eq!(element.stop_events, 0);
    assert!(
        attribute_names(&compiled).is_empty(),
        "the set is the attribute; nothing reparses it at runtime"
    );
}

#[test]
fn data_on_stop_compiles_to_the_set_of_events_that_end_here() {
    let compiled = compile(&document(
        "",
        r#"<div data-on="change" data-on-stop="scroll pan"></div>"#,
    ))
    .expect("every name is an event");

    let element = first(&compiled);
    assert_eq!(element.on_events, UiEventId::Change.bit());
    assert_eq!(element.stop_events, UiEventId::Scroll.bit() | UiEventId::Pan.bit());
}

#[test]
fn an_element_that_names_no_event_carries_empty_sets() {
    let compiled = compile(&document("", "<div></div>")).expect("a plain element compiles");

    let element = first(&compiled);
    assert_eq!((element.on_events, element.stop_events), (0, 0));
}

#[test]
fn a_name_no_published_event_spells_is_refused() {
    let errors = compile(&document(
        "",
        r#"<div data-on="click dragover load" data-on-stop="Click"></div>"#,
    ))
    .expect_err("dragover, load and Click are no published event's name");

    assert_eq!(
        kinds(&errors),
        [
            UiCompileErrorKind::UnknownEvent {
                attribute: "data-on".into(),
                value: "dragover".into()
            },
            UiCompileErrorKind::UnknownEvent {
                attribute: "data-on".into(),
                value: "load".into()
            },
            UiCompileErrorKind::UnknownEvent {
                attribute: "data-on-stop".into(),
                value: "Click".into()
            },
        ]
    );
}

#[test]
fn an_empty_event_list_is_refused() {
    let errors = compile(&document("", r#"<div data-on-stop=" "></div>"#)).expect_err("an empty list says nothing");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::EmptyEventList {
            attribute: "data-on-stop".into()
        }]
    );
    assert_eq!(errors.errors()[0].kind.attribute(), Some("data-on-stop"));
}

#[test]
fn a_component_body_compiles_its_event_sets_at_every_use() {
    let compiled = compile(&document(
        concat!(
            r#"<acacia-component name="x-row">"#,
            r#"<acacia-param name="events"></acacia-param>"#,
            r#"<div data-on="$events"></div></acacia-component>"#,
        ),
        r#"<x-row events="click"></x-row>"#,
    ))
    .expect("the argument names an event");

    assert_eq!(first(&compiled).on_events, UiEventId::Click.bit());
}
