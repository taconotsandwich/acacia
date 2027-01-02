use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetId;
use acacia_core::engine::EntityBits;
use acacia_ui_layout::DirtyFlags;
use acacia_window::PRIMARY_WINDOW_ID;

use super::*;
use crate::{UIBindingId, UIEventId, UIEventPhase, UIFocusDirection, UISelectionKey};

const STATE_HTML: &str = concat!(
    r#"<!DOCTYPE html><html><body>"#,
    r#"<div id="panel" acacia-id="panel"><span id="label">old</span>"#,
    r#"<div command="--play"><span id="child">go</span></div></div>"#,
    r#"</body></html>"#,
);

/// Mount one document on a specific canvas entity in `world`.
fn mounted_on(world: &mut World, canvas: Entity, html: &str) -> MountedUIInstance {
    let document = crate::test_support::document(html);
    crate::systems::build_canvas_state_from_doc(
        world,
        canvas,
        &document,
        None,
        crate::systems::UICanvasBuildConfig {
            mode: crate::RenderMode::ScreenSpaceOverlay,
            scale_mode: crate::CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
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

/// One document, mounted on a constant-pixel overlay canvas. Every test here
/// addresses what it mounted by identity, so what the canvas is never varies.
fn mounted(html: &str) -> (World, MountedUIInstance) {
    let mut world = World::new();
    let canvas = world.spawn();
    let state = mounted_on(&mut world, canvas, html);
    (world, state)
}

fn state() -> (World, MountedUIInstance) {
    mounted(STATE_HTML)
}

/// A document of the controls the runtime drives, one of each, plus the two
/// selection modes an element can declare.
fn controls_state() -> (World, MountedUIInstance) {
    mounted(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<input id="switch" type="checkbox">"#,
        r#"<input id="volume" type="range" min="0" max="10" value="4">"#,
        r#"<button id="go" disabled="true">Go</button>"#,
        r#"<acacia-list-view id="menu" aria-multiselectable="false"></acacia-list-view>"#,
        r#"<acacia-list-view id="tags" aria-multiselectable="true"></acacia-list-view>"#,
        r#"<div id="plain"></div>"#,
        r#"</body></html>"#,
    ))
}

/// The node an authored id names, which every one of these tests writes to by
/// that name.
fn node(world: &World, state: &MountedUIInstance, authored_id: &str) -> Entity {
    state
        .find_authored_node(world, authored_id)
        .expect("test document authors this id")
}

/// The identity of the element an authored id names. Every entry point on this
/// surface is addressed by identity; a name is how a test says which one.
fn handle(world: &World, state: &MountedUIInstance, authored_id: &str) -> Entity {
    state
        .element_handle(world, authored_id)
        .expect("test document authors this id")
}

#[test]
fn presentation_updates_mounted_state_without_touching_the_document() {
    let (mut world, mut state) = state();
    let node_count = state.node_count(&world);
    let label_handle = handle(&world, &state, "label");
    let panel_handle = handle(&world, &state, "panel");

    assert_eq!(
        set_presentation_text(&mut world, &mut state, label_handle, "new"),
        Ok(true)
    );
    assert_eq!(
        set_presentation_text(&mut world, &mut state, label_handle, "new"),
        Ok(false)
    );
    assert_eq!(
        set_presentation_class(&mut world, &mut state, panel_handle, "active", true),
        Ok(true)
    );
    assert_eq!(presentation_text(&world, &state, label_handle), Ok("new".to_owned()));

    let label = node(&world, &state, "label");
    let panel = node(&world, &state, "panel");
    assert_eq!(state.direct_text_content(&world, label).as_deref(), Some("new"));
    assert!(state.classes_at(&world, panel).iter().any(|class| class == "active"));

    // The document a second canvas would mount says what the author wrote.
    assert_eq!(state.node_count(&world), node_count);
    let authored_doc = state.ui_document();
    let doc_label = world.get::<UIElement>(label).unwrap().node_id.unwrap();
    let doc_panel = world.get::<UIElement>(panel).unwrap().node_id.unwrap();
    let label_text = authored_doc
        .text_slot(doc_label)
        .and_then(|slot| slot.text)
        .and_then(|id| authored_doc.text(id));
    assert_eq!(label_text, Some("old"), "the authored text is never rewritten");
    let panel_el = authored_doc.element(doc_panel).unwrap();
    assert!(
        panel_el.classes.is_empty(),
        "the authored class list is never rewritten"
    );
    assert!(
        panel_el.inline_declarations().is_empty(),
        "the authored inline style is never rewritten"
    );
}

/// A handle names an element of one mount. One from another mount names no
/// element here, and one from an earlier mount of this canvas names an element
/// that is gone: the closed error set says which, so a caller can tell "never
/// existed" from "reload it".
#[test]
fn a_handle_from_another_mount_is_refused_before_anything_is_written() {
    let mut world = World::new();
    let other_canvas = world.spawn();
    let canvas = world.spawn();
    let other = mounted_on(&mut world, other_canvas, STATE_HTML);
    let mut state = mounted_on(&mut world, canvas, STATE_HTML);
    let foreign = handle(&world, &other, "panel");
    assert_eq!(
        set_presentation_class(&mut world, &mut state, foreign, "active", true),
        Err(UICommandError::UnknownElement)
    );
    assert_eq!(
        presentation_text(&world, &state, foreign),
        Err(UICommandError::UnknownElement)
    );
    assert!(
        crate::ecs_dom::collect_pre_order(&world, state.root())
            .into_iter()
            .all(|entity| world.get::<UIElement>(entity).is_none_or(|el| el.classes.is_none())),
        "a refused mutation must write nothing"
    );

    other.unmount(&mut world);
    let mut remounted = mounted_on(&mut world, other_canvas, STATE_HTML);
    remounted.adopt_identity_of(&other);
    assert_eq!(
        presentation_text(&world, &remounted, foreign),
        Err(UICommandError::StaleGeneration)
    );
}

/// An element with element children holds no writable text slot, so the write
/// is refused instead of deleting what the author wrote.
#[test]
fn a_text_write_to_an_element_with_children_is_refused() {
    let (mut world, mut state) = state();
    let panel = node(&world, &state, "panel");
    let panel_handle = handle(&world, &state, "panel");
    let children = crate::ecs_dom::ui_children(&world, panel);

    assert_eq!(
        set_presentation_text(&mut world, &mut state, panel_handle, "flattened"),
        Err(UICommandError::TopologyMutation)
    );
    assert_eq!(
        presentation_text(&world, &state, panel_handle),
        Err(UICommandError::WrongValueKind),
        "an element that holds no text slot has no text to answer with"
    );

    assert_eq!(crate::ecs_dom::ui_children(&world, panel), children);
    assert!(
        crate::ecs_dom::collect_pre_order(&world, state.root())
            .into_iter()
            .all(|entity| {
                world.get::<UIElement>(entity).is_none_or(|el| el.text.is_none())
                    && world.get::<UIText>(entity).is_none_or(|text| text.runtime.is_none())
            }),
        "a refused text write stores nothing"
    );
}

#[test]
fn a_custom_state_is_written_by_name_and_read_back_by_the_same_name() {
    let (mut world, mut state) = state();
    let panel_handle = handle(&world, &state, "panel");
    let panel = node(&world, &state, "panel");

    assert_eq!(presentation_state(&world, &state, panel_handle, "expanded"), Ok(false));
    assert_eq!(
        set_presentation_state(&mut world, &mut state, panel_handle, "expanded", true),
        Ok(true)
    );
    assert_eq!(
        set_presentation_state(&mut world, &mut state, panel_handle, "expanded", true),
        Ok(false),
        "setting a state that is already set is not a change"
    );
    assert_eq!(presentation_state(&world, &state, panel_handle, "expanded"), Ok(true));
    assert_eq!(
        presentation_state(&world, &state, panel_handle, "collapsed"),
        Ok(false),
        "one state says nothing about another"
    );
    assert_eq!(
        state.custom_states_at(&world, panel),
        vec![acacia_ui_style::intern_custom_state("expanded")],
        "the element holds the interned identifier, not the name"
    );

    assert_eq!(
        set_presentation_state(&mut world, &mut state, panel_handle, "expanded", false),
        Ok(true)
    );
    assert_eq!(presentation_state(&world, &state, panel_handle, "expanded"), Ok(false));
    assert!(state.custom_states_at(&world, panel).is_empty());
}

#[test]
fn a_state_read_does_not_intern_the_name_and_an_unknown_element_is_refused() {
    let mut world = World::new();
    let other_canvas = world.spawn();
    let canvas = world.spawn();
    let other = mounted_on(&mut world, other_canvas, STATE_HTML);
    let mut state = mounted_on(&mut world, canvas, STATE_HTML);
    let panel_handle = handle(&world, &state, "panel");
    let foreign = handle(&world, &other, "panel");

    assert_eq!(
        presentation_state(&world, &state, panel_handle, "read-but-never-set"),
        Ok(false)
    );
    assert_eq!(
        acacia_ui_style::custom_state_id("read-but-never-set"),
        None,
        "reading a state is not how one comes into being"
    );
    assert_eq!(
        presentation_state(&world, &state, foreign, "expanded"),
        Err(UICommandError::UnknownElement)
    );
    assert_eq!(
        set_presentation_state(&mut world, &mut state, foreign, "expanded", true),
        Err(UICommandError::UnknownElement)
    );
    assert!(
        crate::ecs_dom::collect_pre_order(&world, state.root())
            .into_iter()
            .all(|entity| {
                world
                    .get::<UIElement>(entity)
                    .is_none_or(|el| el.custom_states.is_empty())
            }),
        "a refused mutation must write nothing"
    );
}

#[test]
fn semantic_actions_resolve_from_descendants() {
    let (world, state) = state();
    let child = node(&world, &state, "child");
    let views = crate::ecs_dom::UIWorldViews::new(&world);
    assert_eq!(
        action_id_for_node(views.tree(&state), child),
        Some(UIActionId::from_name("--play"))
    );
    assert_ne!(UIActionId::from_name("play"), UIActionId::from_name("load"));
    assert!(UIActionId::from_name("").is_none());

    let (unprefixed_world, unprefixed) = mounted(concat!(
        r#"<!DOCTYPE html><html><body><div command="show-modal"><span id="builtin"></span></div>"#,
        r#"<div data"#,
        r#"-action="play"><span id="legacy"></span></div>"#,
        r#"<div command="--outer"><button id="plain-btn"><span id="in-plain"></span></button>"#,
        r#"<button id="pop-btn" command="show-popover" commandfor="pop"><span id="in-pop"></span></button></div>"#,
        r#"<div id="pop" popover="auto"></div></body></html>"#,
    ));
    let unprefixed_views = crate::ecs_dom::UIWorldViews::new(&unprefixed_world);
    let tree = unprefixed_views.tree(&unprefixed);
    assert_eq!(
        action_id_for_node(tree, node(&unprefixed_world, &unprefixed, "builtin")),
        None
    );
    assert_eq!(
        action_id_for_node(tree, node(&unprefixed_world, &unprefixed, "legacy")),
        None
    );
    assert_eq!(
        action_id_for_node(tree, node(&unprefixed_world, &unprefixed, "in-plain")),
        None,
        "a plain button stops command resolution instead of leaking to an outer command"
    );
    assert_eq!(
        action_id_for_node(tree, node(&unprefixed_world, &unprefixed, "in-pop")),
        None,
        "a built-in command button stops resolution instead of leaking to an outer custom command"
    );
}

#[test]
fn presentation_open_popup_and_open_modal_distinguish_modal_and_idempotence() {
    let (mut world, mut state) = mounted(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<button id="anchor"></button>"#,
        r#"<dialog id="nonmodal"><span id="inner"></span></dialog>"#,
        r#"<dialog id="modal"></dialog>"#,
        r#"</body></html>"#,
    ));
    let canvas = state.canvas();
    let anchor = state.element_handle(&world, "anchor").unwrap();
    let nonmodal_id = state.element_handle(&world, "nonmodal").unwrap();
    let modal_id = state.element_handle(&world, "modal").unwrap();
    let nonmodal_node = node(&world, &state, "nonmodal");
    let modal_node = node(&world, &state, "modal");

    assert_eq!(
        try_presentation_open_popup(&mut world, &mut state, None, canvas, nonmodal_id, Some(anchor)),
        Ok(true)
    );
    assert!(!state.popups.entry(nonmodal_node).unwrap().behavior.modal);
    assert_eq!(
        try_presentation_open_popup(&mut world, &mut state, None, canvas, nonmodal_id, Some(anchor)),
        Ok(false)
    );

    assert_eq!(
        try_presentation_open_modal(&mut world, &mut state, None, canvas, modal_id, None),
        Ok(true)
    );
    assert!(state.popups.entry(modal_node).unwrap().behavior.modal);
    assert_eq!(
        try_presentation_open_modal(&mut world, &mut state, None, canvas, modal_id, None),
        Ok(false)
    );

    let missing = Entity::new(999, 1);
    assert_eq!(
        try_presentation_open_popup(&mut world, &mut state, None, canvas, missing, None),
        Err(UICommandError::UnknownElement)
    );
    assert_eq!(
        try_presentation_open_modal(&mut world, &mut state, None, canvas, missing, None),
        Err(UICommandError::UnknownElement)
    );
}

include!("focus.rs");
include!("value.rs");
include!("selection.rs");
include!("binding.rs");
include!("text_ranges.rs");
include!("text_selection.rs");
