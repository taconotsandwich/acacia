use acacia_core::AssetId;
use acacia_ui_layout::DirtyFlags;
use acacia_window::PRIMARY_WINDOW_ID;

use super::*;
use crate::{UIBindingId, UIEventId, UIEventPhase, UIFocusDirection, UISelectionKey};

/// One document, mounted on a constant-pixel overlay canvas. Every test here
/// addresses what it mounted by identity, so what the canvas is never varies.
fn mounted(html: &str) -> MountedUIInstance {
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

fn state() -> MountedUIInstance {
    mounted(
        r#"<!DOCTYPE html><html><body><div id="panel" acacia-id="panel"><span id="label">old</span><div command="--play"><span id="child">go</span></div></div></body></html>"#,
    )
}

/// A document of the controls the runtime drives, one of each, plus the two
/// selection modes an element can declare.
fn controls_state() -> MountedUIInstance {
    mounted(
        r#"<!DOCTYPE html><html><body><input id="switch" type="checkbox"><input id="volume" type="range" min="0" max="10" value="4"><button id="go" disabled="true">Go</button><acacia-list-view id="menu" aria-multiselectable="false"></acacia-list-view><acacia-list-view id="tags" aria-multiselectable="true"></acacia-list-view><div id="plain"></div></body></html>"#,
    )
}

/// The node an authored id names, which every one of these tests writes to by
/// that name.
fn node(state: &MountedUIInstance, authored_id: &str) -> u32 {
    state
        .find_authored_node(authored_id)
        .expect("test document authors this id")
}

/// The identity of the element an authored id names. Every entry point on this
/// surface is addressed by identity; a name is how a test says which one.
fn handle(state: &MountedUIInstance, authored_id: &str) -> UIElementId {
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
        set_presentation_class(&mut state, panel_handle, "active", true),
        Ok(true)
    );
    assert_eq!(presentation_text(&state, label_handle), Ok("new".to_owned()));

    let label = node(&state, "label");
    let panel = node(&state, "panel");
    assert_eq!(state.direct_text_content(label).as_deref(), Some("new"));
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
        set_presentation_class(&mut state, foreign, "active", true),
        Err(UICommandError::UnknownElement)
    );
    assert_eq!(presentation_text(&state, foreign), Err(UICommandError::UnknownElement));
    assert!(
        state.live_nodes().all(|node| node.state().classes.is_none()),
        "a refused mutation must write nothing"
    );

    remounted.adopt_identity_of(&other);
    assert_eq!(
        presentation_text(&remounted, foreign),
        Err(UICommandError::StaleGeneration)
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
        Err(UICommandError::TopologyMutation)
    );
    assert_eq!(
        presentation_text(&state, panel_handle),
        Err(UICommandError::WrongValueKind),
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
        Err(UICommandError::UnknownElement)
    );
    assert_eq!(
        set_presentation_state(&mut state, foreign, "expanded", true),
        Err(UICommandError::UnknownElement)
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
        Some(UIActionId::from_name("--play"))
    );
    assert_ne!(UIActionId::from_name("play"), UIActionId::from_name("load"));
    assert!(UIActionId::from_name("").is_none());

    let unprefixed = mounted(concat!(
        r#"<!DOCTYPE html><html><body><div command="show-modal"><span id="builtin"></span></div>"#,
        r#"<div data"#,
        r#"-action="play"><span id="legacy"></span></div>"#,
        r#"<div command="--outer"><button id="plain-btn"><span id="in-plain"></span></button>"#,
        r#"<button id="pop-btn" command="show-popover" commandfor="pop"><span id="in-pop"></span></button></div>"#,
        r#"<div id="pop" popover="auto"></div></body></html>"#,
    ));
    assert_eq!(action_id_for_node(unprefixed.dom(), node(&unprefixed, "builtin")), None);
    assert_eq!(action_id_for_node(unprefixed.dom(), node(&unprefixed, "legacy")), None);
    assert_eq!(
        action_id_for_node(unprefixed.dom(), node(&unprefixed, "in-plain")),
        None,
        "a plain button stops command resolution instead of leaking to an outer command"
    );
    assert_eq!(
        action_id_for_node(unprefixed.dom(), node(&unprefixed, "in-pop")),
        None,
        "a built-in command button stops resolution instead of leaking to an outer custom command"
    );
}

#[test]
fn presentation_open_popup_and_open_modal_distinguish_modal_and_idempotence() {
    let mut state = mounted(concat!(
        r#"<!DOCTYPE html><html><body>"#,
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

    let missing = acacia_ui_api::UIElementId::new(999, 1);
    assert_eq!(
        try_presentation_open_popup(&mut state, None, canvas, missing, None),
        Err(UICommandError::UnknownElement)
    );
    assert_eq!(
        try_presentation_open_modal(&mut state, None, canvas, missing, None),
        Err(UICommandError::UnknownElement)
    );
}

include!("focus.rs");
include!("value.rs");
include!("selection.rs");
include!("binding.rs");
include!("text_ranges.rs");
include!("text_selection.rs");
