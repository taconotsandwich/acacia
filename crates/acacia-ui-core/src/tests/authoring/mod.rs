use crate::authoring::{
    BIND_STYLE_ATTRIBUTE, CORE_AUTHORING_OWNER, EVENT_LISTEN_ATTRIBUTE, EVENT_STOP_ATTRIBUTE, authored_event,
    core_authoring_fragment, is_author_data_attribute,
};
use crate::compiled::binding_attributes;
use acacia_ui_api::{
    SELECTION_MODE_ATTRIBUTE, UI_EVENT_TABLE, UIAuthoringEntryKind, UIAuthoringObligation, UIEventId, UIEventPhase,
    UIEventSet,
};

fn names(kind: UIAuthoringEntryKind) -> Vec<String> {
    core_authoring_fragment()
        .entries()
        .iter()
        .filter(|entry| entry.kind() == kind)
        .map(|entry| entry.name().to_owned())
        .collect()
}

#[test]
fn the_control_elements_the_control_surface_owns_are_authorable() {
    let elements = names(UIAuthoringEntryKind::Element);

    for control in ["button", "input", "textarea", "progress", "meter", "details", "summary"] {
        assert!(elements.iter().any(|name| name == control), "{control}");
    }
}

#[test]
fn every_control_attribute_the_control_surface_reads_is_authorable() {
    let attributes = names(UIAuthoringEntryKind::Attribute);

    for stated in [
        "name", "value", "checked", "disabled", "min", "max", "step", "size", "cols", "rows",
    ] {
        assert!(attributes.iter().any(|name| name == stated), "{stated}");
    }
    assert!(
        !attributes.iter().any(|name| name == "indeterminate"),
        "indeterminate is a pseudo-class state, not an HTML content attribute"
    );
}

#[test]
fn the_document_elements_the_compiler_reads_are_authorable() {
    let elements = names(UIAuthoringEntryKind::Element);

    for structural in [
        "html",
        "head",
        "body",
        "style",
        "link",
        "div",
        "span",
        "address",
        "legend",
        "figure",
        "figcaption",
        "sub",
        "sup",
        "optgroup",
        "details",
        "summary",
        "template",
        "slot",
        "canvas",
        "table",
        "thead",
        "tbody",
        "tfoot",
        "tr",
        "th",
        "td",
        "colgroup",
        "col",
    ] {
        assert!(elements.iter().any(|name| name == structural), "{structural}");
    }
}

#[test]
fn every_standard_html_and_aria_attribute_is_authorable() {
    let attributes = names(UIAuthoringEntryKind::Attribute);

    for stated in [
        "colspan",
        "rowspan",
        "scope",
        "for",
        "autofocus",
        "tabindex",
        "hidden",
        "inert",
        "dir",
        "role",
        "aria-label",
        "aria-description",
        "aria-valuetext",
        "aria-expanded",
        "aria-selected",
        "aria-checked",
        "aria-disabled",
        "aria-hidden",
        "open",
        "slot",
    ] {
        assert!(attributes.iter().any(|name| name == stated), "{stated}");
    }
}

#[test]
fn every_binding_attribute_the_compiler_understands_is_authorable() {
    let attributes = names(UIAuthoringEntryKind::Attribute);

    for (_, attribute) in binding_attributes() {
        assert!(attributes.iter().any(|name| name == attribute), "{attribute}");
    }
    assert!(
        attributes.iter().any(|name| name == BIND_STYLE_ATTRIBUTE),
        "{BIND_STYLE_ATTRIBUTE}"
    );
    assert!(
        attributes.iter().any(|name| name == SELECTION_MODE_ATTRIBUTE),
        "a selection binding is only writable where the selection is declared"
    );
}

#[test]
fn every_accessibility_attribute_the_semantic_tree_reads_is_authorable() {
    let attributes = names(UIAuthoringEntryKind::Attribute);

    for stated in [
        "role",
        "aria-label",
        "aria-description",
        "aria-valuetext",
        "aria-expanded",
        "aria-selected",
        "aria-checked",
        "aria-disabled",
        "aria-hidden",
    ] {
        assert!(attributes.iter().any(|name| name == stated), "{stated}");
    }
}

#[test]
fn every_focus_attribute_the_focus_model_reads_is_authorable() {
    let attributes = names(UIAuthoringEntryKind::Attribute);

    for stated in [
        "tabindex",
        "autofocus",
        "acacia-focusable",
        "acacia-focus-scope",
        "acacia-key-claims",
        "acacia-osk-key",
    ] {
        assert!(attributes.iter().any(|name| name == stated), "{stated}");
    }
    for removed in [
        "focusable",
        "key-claims",
        "focus-scope",
        "navigation-left",
        "navigation-right",
        "navigation-up",
        "navigation-down",
    ] {
        assert!(!attributes.iter().any(|name| name == removed), "removed: {removed}");
    }
}

#[test]
fn every_attribute_the_popup_manager_reads_is_authorable() {
    let attributes = names(UIAuthoringEntryKind::Attribute);

    for stated in [
        "popover",
        "interestfor",
        "closedby",
        "acacia-contextmenu",
        "acacia-popover-arrow",
        "open",
        "command",
        "commandfor",
    ] {
        assert!(attributes.iter().any(|name| name == stated), "{stated}");
    }
    let elements = names(UIAuthoringEntryKind::Element);
    assert!(elements.iter().any(|name| name == "menu"));
    assert!(elements.iter().any(|name| name == "dialog"));
    assert!(!elements.iter().any(|name| name == "tooltip"));
    assert!(!elements.iter().any(|name| name == "context-menu"));
}

#[test]
fn the_event_walk_attributes_are_authorable() {
    let attributes = names(UIAuthoringEntryKind::Attribute);

    for stated in [EVENT_LISTEN_ATTRIBUTE, EVENT_STOP_ATTRIBUTE] {
        assert!(attributes.iter().any(|name| name == stated), "{stated}");
    }
}

#[test]
fn every_published_event_pair_is_named_by_its_web_event() {
    let names = [
        "mount",
        "pointerenter",
        "pointermove",
        "pointerleave",
        "pointerdown",
        "pointerup",
        "pointercancel",
        "click",
        "dblclick",
        "contextmenu",
        "wheel",
        "scroll",
        "scrollend",
        "pan",
        "pinch",
        "focus",
        "blur",
        "focusin",
        "focusout",
        "input",
        "change",
        "command",
        "submit",
        "reset",
        "cancel",
        "dragstart",
        "drag",
        "dragend",
        "dragenter",
        "dragover",
        "drop",
        "dragleave",
        "toggle",
        "keydown",
        "keyup",
        "transitionstart",
        "transitionend",
        "transitioncancel",
        "animationstart",
        "animationiteration",
        "animationend",
        "animationcancel",
        "layout",
    ];
    let mut covered = UIEventSet::EMPTY;
    for name in names {
        let set = authored_event(name).unwrap_or_else(|| panic!("missing web event name `{name}`"));
        covered |= set;
    }
    for row in UI_EVENT_TABLE {
        assert!(
            covered.contains(row.id, row.phase),
            "({:?}, {:?}) was not covered by web event names",
            row.id,
            row.phase
        );
    }

    assert_eq!(
        authored_event("pointerenter"),
        Some(UIEventSet::of(UIEventId::Hover, UIEventPhase::Start))
    );
    assert_eq!(
        authored_event("dragend"),
        Some(
            UIEventSet::of(UIEventId::Drag, UIEventPhase::End) | UIEventSet::of(UIEventId::Drag, UIEventPhase::Cancel)
        )
    );
    assert_eq!(
        authored_event("drop"),
        Some(UIEventSet::of(UIEventId::DragOver, UIEventPhase::End))
    );
    assert_eq!(
        authored_event("toggle"),
        Some(
            UIEventSet::of(UIEventId::Popup, UIEventPhase::Start) | UIEventSet::of(UIEventId::Popup, UIEventPhase::End)
        )
    );
    assert_eq!(
        authored_event("keyup"),
        Some(UIEventSet::of(UIEventId::Key, UIEventPhase::End) | UIEventSet::of(UIEventId::Key, UIEventPhase::Cancel))
    );
    assert_eq!(
        authored_event("animationiteration"),
        Some(UIEventSet::of(UIEventId::Animation, UIEventPhase::Update))
    );
}

#[test]
fn an_event_the_table_never_publishes_or_an_old_name_has_no_name() {
    for missing in [
        "load",
        "Click",
        "",
        "hover",
        "press",
        "drag-over",
        "popup",
        "key",
        "transition",
        "animation",
    ] {
        assert_eq!(authored_event(missing), None, "`{missing}` must not match");
    }
}

#[test]
fn author_data_is_every_non_empty_data_attribute() {
    for author in [
        "data-role",
        "data-label",
        "data-graph-surface",
        "data-online",
        "data-on",
        "data-on-stop",
        "data-on-stp",
        "data-acacia-id",   // legacy-rejected-in-test
        "data-acacia-name", // legacy-rejected-in-test
        "data-drag",        // legacy-rejected-in-test
        "data-drop",        // legacy-rejected-in-test
    ] {
        assert!(is_author_data_attribute(author), "{author}");
    }
    for engine in [
        "acacia-bind-txt",
        "acacia-on-stp",
        "acacia-name",
        "acacia-bogus",
        "data-",
        "aria-label",
        "title",
    ] {
        assert!(!is_author_data_attribute(engine), "{engine}");
    }
}

#[test]
fn no_element_or_attribute_is_declared_twice() {
    let mut elements = names(UIAuthoringEntryKind::Element);
    let count = elements.len();
    elements.sort();
    elements.dedup();
    assert_eq!(elements.len(), count);

    let mut attributes = names(UIAuthoringEntryKind::Attribute);
    let count = attributes.len();
    attributes.sort();
    attributes.dedup();
    assert_eq!(attributes.len(), count);
}

#[test]
fn core_entries_are_engine_owned() {
    let fragment = core_authoring_fragment();

    assert_eq!(fragment.owner().as_str(), CORE_AUTHORING_OWNER);
    assert_eq!(fragment.runtime_extension(), None);
    for entry in fragment.entries() {
        assert!(matches!(entry.obligation(), UIAuthoringObligation::Core { .. }));
    }
}

#[test]
fn capture_attributes_are_owned_by_the_core_action_scenario() {
    let attributes = names(UIAuthoringEntryKind::Attribute);
    assert!(attributes.iter().any(|name| name == "acacia-on-capture"));
    assert!(attributes.iter().any(|name| name == "acacia-on-stop-capture"));
    for (name, id, phase) in [
        ("focusin", UIEventId::FocusIn, UIEventPhase::End),
        ("focusout", UIEventId::FocusOut, UIEventPhase::End),
        ("input", UIEventId::Input, UIEventPhase::End),
        ("dblclick", UIEventId::DoubleClick, UIEventPhase::End),
        ("contextmenu", UIEventId::ContextMenu, UIEventPhase::End),
        ("wheel", UIEventId::Wheel, UIEventPhase::End),
        ("dragover", UIEventId::DragOver, UIEventPhase::Update),
        ("pointercancel", UIEventId::Press, UIEventPhase::Cancel),
    ] {
        assert_eq!(super::authored_event(name), Some(UIEventSet::of(id, phase)), "{name}");
    }
}

#[test]
fn audio_cues_are_not_html_attributes() {
    let attributes = names(UIAuthoringEntryKind::Attribute);
    assert!(
        !attributes
            .iter()
            .any(|name| name == acacia_ui_style::AUDIO_CUE_VOLUME_PROPERTY)
    );
    for slot in acacia_ui_style::AUDIO_CUE_SLOTS {
        assert!(
            !attributes.iter().any(|name| name == slot.css_name),
            "{}",
            slot.css_name
        );
    }
    // Unprefixed cue names are not attributes either.
    for legacy in ["audio-cue-click", "audio-cue-hover", "audio-cue-volume"] {
        assert!(!attributes.iter().any(|name| name == legacy), "{legacy}");
    }
}
