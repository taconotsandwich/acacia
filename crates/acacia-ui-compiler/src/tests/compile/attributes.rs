//! Which attributes an element may carry, and the event sets `acacia-on` and
//! `acacia-on-stop` compile to.

use acacia_ui_api::{UiEventId, UiEventPhase, UiEventSet};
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
    // legacy-rejected-in-test: old data-acacia-id, data-drag, data-drop, data-on, and
    // data-on-stop are plain author data attributes.
    let compiled = compile(&document(
        "",
        concat!(
            r#"<div data-role="primary" "#,
            r#"data-acacia-id="old" data-drag="card" data-drop="slot" "#, // legacy-rejected-in-test
            r#"data-on="click" data-on-stop="click"></div>"#,             // legacy-rejected-in-test
        ),
    ))
    .expect("a data- attribute is the author's");

    assert_eq!(
        attribute_names(&compiled),
        [
            "data-role",
            "data-acacia-id",
            "data-drag",
            "data-drop",
            "data-on",
            "data-on-stop",
        ] // legacy-rejected-in-test
    );
    assert!(compiled.local_ids().is_empty());
    assert_eq!(first(&compiled).on_events, UiEventSet::EMPTY);
    assert_eq!(first(&compiled).stop_events, UiEventSet::EMPTY);
}

#[test]
fn a_misspelled_engine_attribute_is_refused() {
    let errors = compile(&document(
        "",
        r#"<div acacia-bind-txt="name" acacia-on-stp="click" acacia-name="x" acacia-bogus="1"></div>"#,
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
        ["acacia-bind-txt", "acacia-on-stp", "acacia-name", "acacia-bogus"]
    );
}

#[test]
fn acacia_on_compiles_to_the_set_of_events_an_element_hears() {
    let compiled = compile(&document(
        "",
        r#"<div acacia-on="click  drop
              transitionstart"></div>"#,
    ))
    .expect("every name is an event");

    let element = first(&compiled);
    assert_eq!(
        element.on_events,
        UiEventSet::of(UiEventId::Click, UiEventPhase::End)
            | UiEventSet::of(UiEventId::DragOver, UiEventPhase::End)
            | UiEventSet::of(UiEventId::Transition, UiEventPhase::Start)
    );
    assert_eq!(element.stop_events, UiEventSet::EMPTY);
    assert!(
        attribute_names(&compiled).is_empty(),
        "the set is the attribute; nothing reparses it at runtime"
    );
}

#[test]
fn acacia_on_stop_compiles_to_the_set_of_events_that_end_here() {
    let compiled = compile(&document(
        "",
        r#"<div acacia-on="change" acacia-on-stop="scroll pan"></div>"#,
    ))
    .expect("every name is an event");

    let element = first(&compiled);
    assert_eq!(element.on_events, UiEventSet::of(UiEventId::Change, UiEventPhase::End));
    assert_eq!(
        element.stop_events,
        UiEventSet::of(UiEventId::Scroll, UiEventPhase::Update)
            | UiEventSet::of(UiEventId::Pan, UiEventPhase::Start)
            | UiEventSet::of(UiEventId::Pan, UiEventPhase::Update)
            | UiEventSet::of(UiEventId::Pan, UiEventPhase::End)
            | UiEventSet::of(UiEventId::Pan, UiEventPhase::Cancel)
    );
}

#[test]
fn capture_attributes_compile_listener_and_stop_masks() {
    let compiled = compile(&document(
        "",
        r#"<div acacia-on-capture="focusin focusout pointercancel input dblclick contextmenu wheel dragover"
                acacia-on-stop-capture="blur"></div>"#,
    ))
    .expect("capture attributes compile the published web event names");
    let element = first(&compiled);
    let mut captured = UiEventSet::of(UiEventId::Press, UiEventPhase::Cancel)
        | UiEventSet::of(UiEventId::DragOver, UiEventPhase::Update);
    for event in [
        UiEventId::FocusIn,
        UiEventId::FocusOut,
        UiEventId::Input,
        UiEventId::DoubleClick,
        UiEventId::ContextMenu,
        UiEventId::Wheel,
    ] {
        captured |= UiEventSet::of(event, UiEventPhase::End);
    }
    assert_eq!(element.capture_events, captured);
    assert_eq!(
        element.capture_stop_events,
        UiEventSet::of(UiEventId::Focus, UiEventPhase::End)
    );
}

#[test]
fn capture_attributes_reject_unknown_and_empty_event_lists() {
    let errors = compile(&document(
        "",
        r#"<div acacia-on-capture="no-event" acacia-on-stop-capture=" "></div>"#,
    ))
    .expect_err("capture event lists must be nonempty and name published events");
    assert_eq!(
        kinds(&errors),
        [
            UiCompileErrorKind::UnknownEvent {
                attribute: "acacia-on-capture".into(),
                value: "no-event".into(),
            },
            UiCompileErrorKind::EmptyEventList {
                attribute: "acacia-on-stop-capture".into(),
            },
        ]
    );
}

#[test]
fn an_element_that_names_no_event_carries_empty_sets() {
    let compiled = compile(&document("", "<div></div>")).expect("a plain element compiles");

    let element = first(&compiled);
    assert_eq!(
        (element.on_events, element.stop_events),
        (UiEventSet::EMPTY, UiEventSet::EMPTY)
    );
}

#[test]
fn a_name_no_published_event_spells_is_refused() {
    let errors = compile(&document(
        "",
        r#"<div acacia-on="click drag-over load" acacia-on-stop="Click"></div>"#,
    ))
    .expect_err("drag-over, load and Click are no published web event's name");

    assert_eq!(
        kinds(&errors),
        [
            UiCompileErrorKind::UnknownEvent {
                attribute: "acacia-on".into(),
                value: "drag-over".into()
            },
            UiCompileErrorKind::UnknownEvent {
                attribute: "acacia-on".into(),
                value: "load".into()
            },
            UiCompileErrorKind::UnknownEvent {
                attribute: "acacia-on-stop".into(),
                value: "Click".into()
            },
        ]
    );
}

#[test]
fn event_lists_split_on_ascii_whitespace_only() {
    let compiled =
        compile(&document("", r#"<div acacia-on="change&#12;scroll"></div>"#)).expect("both names are events");
    assert_eq!(
        first(&compiled).on_events,
        UiEventSet::of(UiEventId::Change, UiEventPhase::End) | UiEventSet::of(UiEventId::Scroll, UiEventPhase::Update)
    );

    let errors = compile(&document("", r#"<div acacia-on="change&nbsp;scroll"></div>"#))
        .expect_err("U+00A0 belongs to the name, as in any set of space-separated tokens");
    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::UnknownEvent {
            attribute: "acacia-on".into(),
            value: "change\u{a0}scroll".into()
        }]
    );
}

#[test]
fn an_empty_event_list_is_refused() {
    let errors = compile(&document("", r#"<div acacia-on-stop=" "></div>"#)).expect_err("an empty list says nothing");

    assert_eq!(
        kinds(&errors),
        [UiCompileErrorKind::EmptyEventList {
            attribute: "acacia-on-stop".into()
        }]
    );
    assert_eq!(errors.errors()[0].kind.attribute(), Some("acacia-on-stop"));
}

#[test]
fn a_component_body_compiles_its_event_sets_at_every_use() {
    let compiled = compile(&document(
        concat!(
            r#"<acacia-component name="x-row">"#,
            r#"<acacia-param name="events"></acacia-param>"#,
            r#"<div acacia-on="$events"></div></acacia-component>"#,
        ),
        r#"<x-row events="click"></x-row>"#,
    ))
    .expect("the argument names an event");

    assert_eq!(
        first(&compiled).on_events,
        UiEventSet::of(UiEventId::Click, UiEventPhase::End)
    );
}

#[test]
fn audio_cue_attributes_are_refused() {
    // Audio cues are CSS properties, so their HTML attribute spellings are unknown attributes.
    let errors = compile(&document(
        "",
        concat!(
            r#"<button audio-cue-click="sfx/click.wav" "#,
            r#"-acacia-audio-cue-click="sfx/click.wav" "#,
            r#"audio-cue-volume="0.5"></button>"#,
        ),
    ))
    .expect_err("audio cue HTML attributes must be rejected");

    assert_eq!(
        kinds(&errors),
        [
            UiCompileErrorKind::UnknownAttribute {
                name: "audio-cue-click".into()
            },
            UiCompileErrorKind::UnknownAttribute {
                name: "-acacia-audio-cue-click".into()
            },
            UiCompileErrorKind::UnknownAttribute {
                name: "audio-cue-volume".into()
            },
        ]
    );
}

#[test]
fn an_engine_attribute_the_web_names_otherwise_is_refused() {
    // legacy-rejected-in-test: each engine spelling the web, CSS or an
    // `acacia-` name replaced is an unknown attribute on any element.
    let removed = [
        "focusable",
        "focus-scope",
        "key-claims",
        "navigation-up",
        "navigation-right",
        "navigation-down",
        "navigation-left",
        "digits-only",
        "selection-mode",
        "orientation",
        "popup-anchor",
        "popup-placement",
        "popup-alignment",
        "popup-offset",
        "popup-flip",
        "popup-arrow",
        "dismiss-on-click-away",
        "dismiss-on-escape",
        "tooltip-delay",
        "modal",
        "context-menu-for",
        "context-menu",
        "item-height",
        "estimated-item-height",
        "column-width",
        "overscan",
        "field",
        "sortable",
        "material",
    ];
    for name in removed {
        let errors = compile(&document("", &format!(r#"<div {name}="1"></div>"#)))
            .expect_err("the engine reads no attribute by this name");
        assert_eq!(
            kinds(&errors),
            [UiCompileErrorKind::UnknownAttribute { name: name.into() }],
            "{name}"
        );
    }
}

#[test]
fn class_uses_html_ascii_whitespace() {
    let compiled = compile(&document(
        "",
        "<div class=\" alpha&#9;beta&#10;gamma&#12;delta&#13;epsilon zeta&nbsp;eta theta&#11;iota \"></div>",
    ))
    .unwrap();
    let classes: Vec<_> = first(&compiled)
        .classes
        .iter()
        .map(|&class| compiled.string(class))
        .collect();
    assert_eq!(
        classes,
        [
            "alpha",
            "beta",
            "gamma",
            "delta",
            "epsilon",
            "zeta\u{a0}eta",
            "theta\u{b}iota"
        ]
    );
}
