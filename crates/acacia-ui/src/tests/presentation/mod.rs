use acacia_window::PRIMARY_WINDOW_ID;

use super::*;
use crate::UiSelectionKey;

fn state() -> MountedUiInstance {
    let document = crate::tests::document(
        r#"<html><body><div id="panel" data-acacia-id="panel"><span id="label">old</span><div data-action="play"><span id="child">go</span></div></div></body></html>"#,
    );
    crate::systems::build_canvas_state_from_doc(
        &document,
        None,
        crate::systems::UICanvasBuildConfig {
            mode: crate::RenderMode::ScreenSpaceOverlay,
            scale_mode: crate::CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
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
        },
    )
}

/// A document of the controls the runtime drives, one of each, plus the two
/// selection modes an element can declare.
fn controls_state() -> MountedUiInstance {
    let document = crate::tests::document(
        r#"<html><body><toggle id="switch"></toggle><slider id="volume" min="0" max="10" value="4"></slider><button id="go" disabled="true">Go</button><div id="menu" selection-mode="single"></div><div id="tags" selection-mode="multiple"></div><div id="plain"></div></body></html>"#,
    );
    crate::systems::build_canvas_state_from_doc(
        &document,
        None,
        crate::systems::UICanvasBuildConfig {
            mode: crate::RenderMode::ScreenSpaceOverlay,
            scale_mode: crate::CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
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
        },
    )
}

/// The identifier of one canonical longhand, by CSS name.
fn longhand(css_name: &str) -> UiPropertyId {
    acacia_ui_style::longhand_id(css_name).expect("test names a canonical longhand")
}

/// What the instance stored for one longhand of an element's runtime style
/// overrides, as the CSS it was written with.
fn written_style(state: &MountedUiInstance, element: u32, css_name: &str) -> Option<String> {
    let property = longhand(css_name);
    state
        .view()
        .presentation(element)
        .iter()
        .find(|declaration| declaration.longhand() == Some(property))
        .map(|declaration| declaration.value.css().to_owned())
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

    assert_eq!(
        set_presentation_text(&mut state, label_handle, "new"),
        Ok(true)
    );
    assert_eq!(
        set_presentation_text(&mut state, label_handle, "new"),
        Ok(false)
    );
    assert_eq!(
        set_presentation_style(&mut state, panel_handle, longhand("display"), "none"),
        Ok(true)
    );
    assert_eq!(
        set_presentation_class(&mut state, panel_handle, "active", true),
        Ok(true)
    );
    assert_eq!(
        presentation_text(&state, label_handle),
        Ok("new".to_owned())
    );

    let label = node(&state, "label");
    let panel = node(&state, "panel");
    assert_eq!(state.direct_text_content(label).as_deref(), Some("new"));
    assert_eq!(
        written_style(&state, panel, "display").as_deref(),
        Some("none")
    );
    assert!(state
        .classes_at(panel)
        .iter()
        .any(|class| class == "active"));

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

#[test]
fn runtime_style_writes_reach_any_canonical_longhand() {
    let mut state = state();
    let panel_handle = handle(&state, "panel");
    // Nothing gates which longhand a script may write: the cascade re-parses
    // the value under the longhand's own name.
    assert_eq!(
        set_presentation_style(
            &mut state,
            panel_handle,
            longhand("border-top-width"),
            "2px"
        ),
        Ok(true)
    );
    assert_eq!(
        set_presentation_style(&mut state, panel_handle, longhand("grid-column"), "1 / 3"),
        Ok(true)
    );
    let panel = node(&state, "panel");
    assert_eq!(
        written_style(&state, panel, "border-top-width").as_deref(),
        Some("2px")
    );
    assert_eq!(
        written_style(&state, panel, "grid-column").as_deref(),
        Some("1 / 3")
    );
}

#[test]
fn an_emptied_style_write_hands_the_longhand_back_to_the_cascade() {
    let mut state = state();
    let panel = node(&state, "panel");
    let panel_handle = handle(&state, "panel");
    assert_eq!(
        set_presentation_style(&mut state, panel_handle, longhand("display"), "none"),
        Ok(true)
    );
    assert_eq!(
        set_presentation_style(&mut state, panel_handle, longhand("display"), ""),
        Ok(true)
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

    // An identifier naming no longhand is refused, not written through.
    let mut state = state();
    let panel_handle = handle(&state, "panel");
    assert_eq!(
        set_presentation_style(&mut state, panel_handle, UiPropertyId::ZERO, "4px"),
        Err(UiCommandError::PropertyNotWritable)
    );
    assert_eq!(
        set_presentation_style(&mut state, panel_handle, UiPropertyId::new(u32::MAX), "4px"),
        Err(UiCommandError::PropertyNotWritable)
    );
    assert!(
        state.nodes.iter().all(|node| node.presentation.is_empty()),
        "a refused mutation must write nothing"
    );
}

/// Every canonical longhand is a runtime mutation target, and the value a
/// script writes is checked against that longhand's own grammar rather than
/// stored and quietly dropped by the cascade.
#[test]
fn the_writable_set_is_every_canonical_longhand_and_only_values_they_accept() {
    let mut state = state();
    let panel = node(&state, "panel");
    let panel_handle = handle(&state, "panel");
    for row in acacia_ui_style::longhands() {
        let name = row.name();
        assert_eq!(
            set_presentation_style(&mut state, panel_handle, row.id(), row.initial()),
            Ok(true),
            "`{name}` must accept its own initial value"
        );
        assert_eq!(
            set_presentation_style(&mut state, panel_handle, row.id(), "!"),
            Err(UiCommandError::WrongValueKind),
            "`{name}` must refuse a value its grammar rejects"
        );
        assert_eq!(
            written_style(&state, panel, name).as_deref(),
            Some(row.initial()),
            "a refused value must not overwrite the stored one"
        );
    }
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
        set_presentation_style(&mut state, foreign, longhand("display"), "none"),
        Err(UiCommandError::UnknownElement)
    );
    assert_eq!(
        presentation_text(&state, foreign),
        Err(UiCommandError::UnknownElement)
    );
    assert!(
        state.nodes.iter().all(|node| node.presentation.is_empty()),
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
        state.nodes.iter().all(|node| node.text.is_none()),
        "a refused text write stores nothing"
    );
}

#[test]
fn a_custom_state_is_written_by_name_and_read_back_by_the_same_name() {
    let mut state = state();
    let panel_handle = handle(&state, "panel");
    let panel = node(&state, "panel");

    assert_eq!(
        presentation_state(&state, panel_handle, "expanded"),
        Ok(false)
    );
    assert_eq!(
        set_presentation_state(&mut state, panel_handle, "expanded", true),
        Ok(true)
    );
    assert_eq!(
        set_presentation_state(&mut state, panel_handle, "expanded", true),
        Ok(false),
        "setting a state that is already set is not a change"
    );
    assert_eq!(
        presentation_state(&state, panel_handle, "expanded"),
        Ok(true)
    );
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
    assert_eq!(
        presentation_state(&state, panel_handle, "expanded"),
        Ok(false)
    );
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
        state.nodes.iter().all(|node| node.custom_states.is_empty()),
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
}

include!("value.rs");
include!("selection.rs");
