use acacia_core::AssetId;
use acacia_ui_layout::DirtyFlags;
use acacia_window::PRIMARY_WINDOW_ID;

use super::*;
use crate::test_support::{color_value, integer_value, keyword_value, number_value, px_value};
use crate::{UiBindingId, UiEventId, UiEventPhase, UiFocusDirection, UiSelectionKey};

/// One document, mounted on a constant-pixel overlay canvas. Every test here
/// addresses what it mounted by identity, so what the canvas is never varies.
fn mounted(html: &str) -> MountedUiInstance {
    let document = crate::test_support::document(html);
    crate::systems::build_canvas_state_from_doc(
        &document,
        None,
        crate::systems::UICanvasBuildConfig {
            mode: crate::RenderMode::ScreenSpaceOverlay,
            scale_mode: crate::CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: crate::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    )
}

fn state() -> MountedUiInstance {
    mounted(
        r#"<html><body><div id="panel" acacia-id="panel"><span id="label">old</span><div command="--play"><span id="child">go</span></div></div></body></html>"#,
    )
}

/// A document of the controls the runtime drives, one of each, plus the two
/// selection modes an element can declare.
fn controls_state() -> MountedUiInstance {
    mounted(
        r#"<html><body><input id="switch" type="checkbox"><input id="volume" type="range" min="0" max="10" value="4"><button id="go" disabled="true">Go</button><acacia-list-view id="menu" aria-multiselectable="false"></acacia-list-view><acacia-list-view id="tags" aria-multiselectable="true"></acacia-list-view><div id="plain"></div></body></html>"#,
    )
}

/// The identifier of one canonical longhand, by CSS name.
fn longhand(css_name: &str) -> UiPropertyId {
    acacia_ui_style::longhand_id(css_name).expect("test names a canonical longhand")
}

/// What the instance stored for one longhand of an element's runtime style
/// overrides, as the typed value the cascade will use. A runtime override is
/// written as canonical data, so there is no CSS behind it to compare.
fn written_style(state: &MountedUiInstance, element: u32, css_name: &str) -> Option<acacia_ui_style::CssProperty> {
    let property = longhand(css_name);
    state
        .view()
        .presentation(element)
        .iter()
        .find(|declaration| declaration.longhand() == Some(property))
        .and_then(|declaration| declaration.parsed().cloned())
}

/// The node an authored id names, which every one of these tests writes to by
/// that name.
fn node(state: &MountedUiInstance, authored_id: &str) -> u32 {
    state
        .find_authored_node(authored_id)
        .expect("test document authors this id")
}

/// The identity of the element an authored id names. Every entry point on this
/// surface is addressed by identity; a name is how a test says which one.
fn handle(state: &MountedUiInstance, authored_id: &str) -> UiElementId {
    state
        .element_handle(authored_id)
        .expect("test document authors this id")
}

#[test]
fn presentation_updates_mounted_state_without_touching_the_document() {
    let mut state = state();
    let node_count = state.dom().nodes.len();
    let label_handle = handle(&state, "label");
    let panel_handle = handle(&state, "panel");

    assert_eq!(set_presentation_text(&mut state, label_handle, "new"), Ok(true));
    assert_eq!(set_presentation_text(&mut state, label_handle, "new"), Ok(false));
    assert_eq!(
        set_presentation_style(
            &mut state,
            panel_handle,
            longhand("display"),
            &keyword_value("none"),
            &[]
        ),
        Ok(true)
    );
    assert_eq!(
        set_presentation_class(&mut state, panel_handle, "active", true),
        Ok(true)
    );
    assert_eq!(presentation_text(&state, label_handle), Ok("new".to_owned()));

    let label = node(&state, "label");
    let panel = node(&state, "panel");
    assert_eq!(state.direct_text_content(label).as_deref(), Some("new"));
    assert_eq!(
        written_style(&state, panel, "display"),
        Some(acacia_ui_style::CssProperty::Display(acacia_ui_style::Display::None))
    );
    assert!(state.classes_at(panel).iter().any(|class| class == "active"));

    // The document a second canvas would mount says what the author wrote.
    assert_eq!(state.dom().nodes.len(), node_count);
    assert_eq!(
        state.dom().direct_text_content(label).as_deref(),
        Some("old"),
        "the authored text is never rewritten"
    );
    assert!(
        state.dom().nodes[panel as usize].classes.is_empty(),
        "the authored class list is never rewritten"
    );
    assert!(
        state.dom().nodes[panel as usize].inline_style.is_empty(),
        "the authored inline style is never rewritten"
    );
}

/// A canonical value reaches the longhand it was written for, whatever kind
/// of payload it carries, and it is stored as the typed value the cascade uses
/// rather than as text to be read again later.
#[test]
fn runtime_style_writes_carry_every_payload_kind_a_longhand_takes() {
    let mut state = state();
    let panel_handle = handle(&state, "panel");
    for (name, value, expected) in [
        (
            "border-top-width",
            px_value(2.0),
            acacia_ui_style::CssProperty::BorderTopWidth(acacia_ui_style::LengthPercentage::Px(2.0)),
        ),
        ("opacity", number_value(0.5), acacia_ui_style::CssProperty::Opacity(0.5)),
        (
            "z-index",
            integer_value(3),
            acacia_ui_style::CssProperty::ZIndex(acacia_ui_style::ZIndex::Integer(3)),
        ),
        (
            "display",
            keyword_value("none"),
            acacia_ui_style::CssProperty::Display(acacia_ui_style::Display::None),
        ),
    ] {
        assert_eq!(
            set_presentation_style(&mut state, panel_handle, longhand(name), &value, &[]),
            Ok(true),
            "`{name}` takes this payload"
        );
        let panel = node(&state, "panel");
        assert_eq!(written_style(&state, panel, name), Some(expected), "{name}");
    }
}

#[test]
fn a_cleared_style_hands_the_longhand_back_to_the_cascade() {
    let mut state = state();
    let panel = node(&state, "panel");
    let panel_handle = handle(&state, "panel");
    assert_eq!(
        set_presentation_style(
            &mut state,
            panel_handle,
            longhand("display"),
            &keyword_value("none"),
            &[]
        ),
        Ok(true)
    );
    assert_eq!(
        clear_presentation_style(&mut state, panel_handle, longhand("display")),
        Ok(true)
    );
    assert_eq!(
        clear_presentation_style(&mut state, panel_handle, longhand("display")),
        Ok(false),
        "clearing what is already the cascade's changes nothing"
    );
    assert_eq!(written_style(&state, panel, "display"), None);
    assert!(
        state.view().presentation(panel).is_empty(),
        "clearing the last override leaves nothing behind"
    );
}

#[test]
fn a_shorthand_is_never_a_runtime_mutation_target() {
    // A shorthand is expanded before the cascade, so it carries no identifier
    // at all and a caller has nothing to name it with.
    for name in acacia_ui_style::shorthand_css_names() {
        assert_eq!(acacia_ui_style::longhand_id(name), None, "{name}");
    }

    // An identifier naming no longhand is refused, not written through, and
    // clearing one is refused the same way.
    let mut state = state();
    let panel_handle = handle(&state, "panel");
    for property in [UiPropertyId::ZERO, UiPropertyId::new(u32::MAX)] {
        assert_eq!(
            set_presentation_style(&mut state, panel_handle, property, &px_value(4.0), &[]),
            Err(UiCommandError::PropertyNotWritable)
        );
        assert_eq!(
            clear_presentation_style(&mut state, panel_handle, property),
            Err(UiCommandError::PropertyNotWritable)
        );
    }
    assert!(
        state.live_nodes().all(|node| node.state().presentation.is_empty()),
        "a refused mutation must write nothing"
    );
}

/// The registry row is the gate. A payload of a kind the row does not declare
/// is refused for every longhand, and a keyword the row does not list is
/// refused just as flatly -- a keyword identifier is shared by every property
/// that accepts that spelling, so what makes `flex-start` a `justify-content`
/// value and not a `width` one is the row, not the number.
#[test]
fn a_longhand_takes_only_the_payload_kinds_and_keywords_its_row_declares() {
    let mut state = state();
    let panel = node(&state, "panel");
    let panel_handle = handle(&state, "panel");
    let asset = crate::UiPropertyValue::new(crate::UiPropertyValueData::AssetId([7; 16]));
    let boolean = crate::UiPropertyValue::new(crate::UiPropertyValueData::Boolean(true.into()));
    for row in acacia_ui_style::longhands() {
        let name = row.name();
        let wrong = if row.value_kinds().contains(&acacia_ui_api::UiPropertyValueKind::AssetId) {
            &boolean
        } else {
            &asset
        };
        assert_eq!(
            set_presentation_style(&mut state, panel_handle, row.id(), wrong, &[]),
            Err(UiCommandError::WrongValueKind),
            "`{name}` must refuse a payload kind it does not declare"
        );
        for spelling in row.keywords() {
            assert_eq!(
                set_presentation_style(&mut state, panel_handle, row.id(), &keyword_value(spelling), &[]),
                Ok(true),
                "`{name}` must accept the keyword `{spelling}` its own row lists"
            );
            assert_eq!(clear_presentation_style(&mut state, panel_handle, row.id()), Ok(true));
        }
        assert_eq!(
            set_presentation_style(
                &mut state,
                panel_handle,
                row.id(),
                &keyword_value("acacia-no-such-keyword"),
                &[]
            ),
            Err(UiCommandError::WrongValueKind),
            "`{name}` must refuse a keyword its row does not list"
        );
    }
    assert!(
        state.view().presentation(panel).is_empty(),
        "a sweep that clears what it writes leaves nothing behind"
    );
}

/// A longhand whose value has no canonical payload yet cannot be written at
/// all. The set can only shrink: `acacia-ui-style` pins which rows declare no
/// kinds, and every one of them refuses every payload.
#[test]
fn a_longhand_with_no_canonical_payload_refuses_every_value() {
    let mut state = state();
    let panel_handle = handle(&state, "panel");
    let probes = [
        px_value(4.0),
        number_value(1.0),
        integer_value(1),
        keyword_value("none"),
        keyword_value("auto"),
        color_value([0.0, 0.0, 0.0, 1.0]),
    ];
    let mut refused = 0;
    for row in acacia_ui_style::longhands() {
        if !row.value_kinds().is_empty() {
            continue;
        }
        refused += 1;
        for probe in &probes {
            assert_eq!(
                set_presentation_style(&mut state, panel_handle, row.id(), probe, &[]),
                Err(UiCommandError::WrongValueKind),
                "`{}` declares no payload kinds and must refuse every value",
                row.name()
            );
        }
    }
    assert!(refused > 0, "the pinned set of such rows is not empty");
}

/// A handle names an element of one mount. One from another mount names no
/// element here, and one from an earlier mount of this canvas names an element
/// that is gone: the closed error set says which, so a caller can tell "never
/// existed" from "reload it".
#[test]
fn a_handle_from_another_mount_is_refused_before_anything_is_written() {
    let other = state();
    let mut remounted = state();
    let mut state = state();
    let foreign = handle(&other, "panel");
    assert_eq!(
        set_presentation_style(&mut state, foreign, longhand("display"), &keyword_value("none"), &[]),
        Err(UiCommandError::UnknownElement)
    );
    assert_eq!(presentation_text(&state, foreign), Err(UiCommandError::UnknownElement));
    assert!(
        state.live_nodes().all(|node| node.state().presentation.is_empty()),
        "a refused mutation must write nothing"
    );

    remounted.adopt_identity_of(&other);
    assert_eq!(
        presentation_text(&remounted, foreign),
        Err(UiCommandError::StaleGeneration)
    );
}

/// An element with element children holds no writable text slot, so the write
/// is refused instead of deleting what the author wrote.
#[test]
fn a_text_write_to_an_element_with_children_is_refused() {
    let mut state = state();
    let panel = node(&state, "panel");
    let panel_handle = handle(&state, "panel");
    let children = state.dom().node(panel).children.clone();

    assert_eq!(
        set_presentation_text(&mut state, panel_handle, "flattened"),
        Err(UiCommandError::TopologyMutation)
    );
    assert_eq!(
        presentation_text(&state, panel_handle),
        Err(UiCommandError::WrongValueKind),
        "an element that holds no text slot has no text to answer with"
    );

    assert_eq!(state.dom().node(panel).children, children);
    assert!(
        state.live_nodes().all(|node| node.state().text.is_none()),
        "a refused text write stores nothing"
    );
}

#[test]
fn a_custom_state_is_written_by_name_and_read_back_by_the_same_name() {
    let mut state = state();
    let panel_handle = handle(&state, "panel");
    let panel = node(&state, "panel");

    assert_eq!(presentation_state(&state, panel_handle, "expanded"), Ok(false));
    assert_eq!(
        set_presentation_state(&mut state, panel_handle, "expanded", true),
        Ok(true)
    );
    assert_eq!(
        set_presentation_state(&mut state, panel_handle, "expanded", true),
        Ok(false),
        "setting a state that is already set is not a change"
    );
    assert_eq!(presentation_state(&state, panel_handle, "expanded"), Ok(true));
    assert_eq!(
        presentation_state(&state, panel_handle, "collapsed"),
        Ok(false),
        "one state says nothing about another"
    );
    assert_eq!(
        state.custom_states_at(panel),
        &[acacia_ui_style::intern_custom_state("expanded")],
        "the element holds the interned identifier, not the name"
    );

    assert_eq!(
        set_presentation_state(&mut state, panel_handle, "expanded", false),
        Ok(true)
    );
    assert_eq!(presentation_state(&state, panel_handle, "expanded"), Ok(false));
    assert!(state.custom_states_at(panel).is_empty());
}

#[test]
fn a_state_read_does_not_intern_the_name_and_an_unknown_element_is_refused() {
    let other = state();
    let mut state = state();
    let panel_handle = handle(&state, "panel");
    let foreign = handle(&other, "panel");

    assert_eq!(
        presentation_state(&state, panel_handle, "read-but-never-set"),
        Ok(false)
    );
    assert_eq!(
        acacia_ui_style::custom_state_id("read-but-never-set"),
        None,
        "reading a state is not how one comes into being"
    );
    assert_eq!(
        presentation_state(&state, foreign, "expanded"),
        Err(UiCommandError::UnknownElement)
    );
    assert_eq!(
        set_presentation_state(&mut state, foreign, "expanded", true),
        Err(UiCommandError::UnknownElement)
    );
    assert!(
        state.live_nodes().all(|node| node.state().custom_states.is_empty()),
        "a refused mutation must write nothing"
    );
}

#[test]
fn semantic_actions_resolve_from_descendants() {
    let state = state();
    let child = node(&state, "child");
    assert_eq!(
        action_id_for_node(state.dom(), child),
        Some(UiActionId::from_name("play"))
    );
    assert_ne!(UiActionId::from_name("play"), UiActionId::from_name("load"));
    assert!(UiActionId::from_name("").is_zero());

    let unprefixed = mounted(concat!(
        r#"<html><body><div command="show-modal"><span id="builtin"></span></div>"#,
        r#"<div data"#,
        r#"-action="play"><span id="legacy"></span></div></body></html>"#,
    ));
    assert_eq!(action_id_for_node(unprefixed.dom(), node(&unprefixed, "builtin")), None);
    assert_eq!(action_id_for_node(unprefixed.dom(), node(&unprefixed, "legacy")), None);
}

#[test]
fn presentation_open_popup_and_open_modal_distinguish_modal_and_idempotence() {
    let mut state = mounted(concat!(
        r#"<html><body>"#,
        r#"<button id="anchor"></button>"#,
        r#"<dialog id="nonmodal"><span id="inner"></span></dialog>"#,
        r#"<dialog id="modal"></dialog>"#,
        r#"</body></html>"#,
    ));
    let canvas = acacia_core::Entity::new(1, 0);
    let anchor = state.element_handle("anchor").unwrap();
    let nonmodal_id = state.element_handle("nonmodal").unwrap();
    let modal_id = state.element_handle("modal").unwrap();
    let nonmodal_node = node(&state, "nonmodal");
    let modal_node = node(&state, "modal");

    assert_eq!(
        try_presentation_open_popup(&mut state, None, canvas, nonmodal_id, Some(anchor)),
        Ok(true)
    );
    assert!(!state.popups.entry(nonmodal_node).unwrap().behavior.modal);
    assert_eq!(
        try_presentation_open_popup(&mut state, None, canvas, nonmodal_id, Some(anchor)),
        Ok(false)
    );

    assert_eq!(
        try_presentation_open_modal(&mut state, None, canvas, modal_id, None),
        Ok(true)
    );
    assert!(state.popups.entry(modal_node).unwrap().behavior.modal);
    assert_eq!(
        try_presentation_open_modal(&mut state, None, canvas, modal_id, None),
        Ok(false)
    );

    let missing = acacia_ui_api::UiElementId::new(999, 1);
    assert_eq!(
        try_presentation_open_popup(&mut state, None, canvas, missing, None),
        Err(UiCommandError::UnknownElement)
    );
    assert_eq!(
        try_presentation_open_modal(&mut state, None, canvas, missing, None),
        Err(UiCommandError::UnknownElement)
    );
}

include!("focus.rs");
include!("value.rs");
include!("selection.rs");
include!("binding.rs");
include!("text_ranges.rs");
include!("text_selection.rs");
