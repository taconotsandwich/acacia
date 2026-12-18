//! What a mount owns, and what it borrows.
//!
//! The document is shared and immutable; everything a canvas does to it lives
//! on the instance. These tests pin that line: two mounts of one document never
//! see each other's state, a write reaches the mount and not the document, and
//! a handle names a node of one mount of one canvas or nothing at all.

mod compiled;

use acacia_ui_api::{UIElementId, UIStateId};

use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{
    MediaEnvironment, PseudoState, StyleContext, StyleResolver, intern_custom_state, parse_stylesheet,
};

use super::*;

mod collection;
mod liveness;
mod parts;
mod select;
mod urls;

/// The document both mounts of these tests share.
const MARKUP: &str =
    r#"<!DOCTYPE html><html><body><div id="panel"><span id="label">authored</span></div></body></html>"#;

/// The node an authored id names.
fn node(state: &MountedUIInstance, authored_id: &str) -> u32 {
    state
        .find_authored_node(authored_id)
        .expect("test document authors this id")
}

/// One mount of a document the runtime built itself, so a tag the authoring
/// surface does not publish can still be mounted.
fn mount_built(dom: DomTree) -> MountedUIInstance {
    MountedUIInstance::new(Arc::new(crate::test_support::from_dom(dom, Vec::new())), None)
}

#[test]
fn two_mounts_of_one_document_keep_their_own_runtime_state() {
    let document = Arc::new(crate::test_support::document(MARKUP));
    let mut first = MountedUIInstance::new(Arc::clone(&document), None);
    let second = MountedUIInstance::new(Arc::clone(&document), None);
    let panel = node(&first, "panel");
    let label = node(&first, "label");

    first.hovered_node = Some(panel);
    first.nodes[panel as usize].pseudo_state.insert(PseudoState::HOVER);
    first.nodes[panel as usize].scroll_offset = [0.0, 24.0];
    assert_eq!(first.live_node_mut(label).unwrap().write_text("written"), Ok(true));
    assert!(first.live_node_mut(panel).unwrap().write_class("active", true));
    assert!(
        first
            .live_node_mut(panel)
            .unwrap()
            .write_custom_state(intern_custom_state("expanded"), true)
    );
    assert!(first.live_node_mut(panel).unwrap().set_value("data-open", "true"));

    // The other canvas mounted the same document and sees none of it.
    assert_eq!(second.hovered_node, None);
    assert_eq!(second.nodes[panel as usize].pseudo_state, PseudoState::empty());
    assert_eq!(second.nodes[panel as usize].scroll_offset, [0.0, 0.0]);
    assert_eq!(second.direct_text_content(label).as_deref(), Some("authored"));
    assert!(!second.classes_at(panel).iter().any(|class| class == "active"));
    assert!(second.custom_states_at(panel).is_empty());
    assert_eq!(second.value_at(panel, "data-open"), None);

    // And the document itself still says what the author wrote.
    assert_eq!(
        crate::test_support::fixture_dom(&document)
            .direct_text_content(label)
            .as_deref(),
        Some("authored")
    );
    assert!(
        crate::test_support::fixture_dom(&document).nodes[panel as usize]
            .classes
            .is_empty()
    );
    assert!(
        crate::test_support::fixture_dom(&document).nodes[panel as usize]
            .inline_style
            .is_empty()
    );
    assert_eq!(
        crate::test_support::fixture_dom(&document)
            .node(panel)
            .attribute("data-open"),
        None
    );
}

#[test]
fn a_handle_from_before_a_remount_is_stale_and_the_new_one_resolves() {
    let first = MountedUIInstance::new(Arc::new(crate::test_support::document(MARKUP)), None);
    let panel = node(&first, "panel");
    let before = first.identify(panel);
    assert_eq!(first.resolve(before), Ok(panel));

    let mut second = MountedUIInstance::new(Arc::new(crate::test_support::document(MARKUP)), None);
    second.adopt_identity_of(&first);

    assert_eq!(
        second.resolve(before),
        Err(UIHandleRefusal::Stale),
        "a handle from the mount this one replaced names nothing here"
    );
    let after = second.identify(panel);
    assert_ne!(after, before, "the remount hands out a new generation");
    assert_eq!(second.resolve(after), Ok(panel));
    assert_eq!(second.generation(), first.generation() + 1);
}

#[test]
fn a_handle_from_another_canvas_is_refused_as_foreign() {
    let document = Arc::new(crate::test_support::document(MARKUP));
    let first = MountedUIInstance::new(Arc::clone(&document), None);
    let second = MountedUIInstance::new(Arc::clone(&document), None);
    let panel = node(&first, "panel");
    let handle = first.identify(panel);

    assert_eq!(
        second.resolve(handle),
        Err(UIHandleRefusal::ForeignInstance),
        "the same document mounted twice is two sets of elements"
    );
    assert_eq!(first.resolve(handle), Ok(panel));
    assert_eq!(
        first.resolve(UIElementId::NONE),
        Err(UIHandleRefusal::ForeignInstance),
        "the reserved empty identity names nothing anywhere"
    );
    assert_eq!(first.element_handle("panel"), Some(handle));
    assert_eq!(first.element_handle("absent"), None);
}

#[test]
fn a_text_write_changes_the_mount_and_leaves_the_document_untouched() {
    let document = Arc::new(crate::test_support::document(
        r#"<!DOCTYPE html><html><body><span id="label">authored</span><div id="empty"></div></body></html>"#,
    ));
    let mut state = MountedUIInstance::new(Arc::clone(&document), None);
    let label = node(&state, "label");
    let empty = node(&state, "empty");
    let node_count = crate::test_support::fixture_dom(&document).nodes.len();

    // The compiler states the slots: an element with one text run writes that
    // run, an element authored empty holds its text itself.
    assert!(
        state
            .text_slot_of(label)
            .expect("a lone text run is a slot")
            .text
            .is_some()
    );
    assert!(
        state
            .text_slot_of(empty)
            .expect("an element authored empty is a slot")
            .text
            .is_none()
    );

    assert_eq!(state.live_node_mut(label).unwrap().write_text("written"), Ok(true));
    assert_eq!(
        state.live_node_mut(label).unwrap().write_text("written"),
        Ok(false),
        "writing what is already there is not a change"
    );
    assert_eq!(state.live_node_mut(empty).unwrap().write_text("grown"), Ok(true));

    assert_eq!(state.direct_text_content(label).as_deref(), Some("written"));
    assert_eq!(state.direct_text_content(empty).as_deref(), Some("grown"));
    assert_eq!(
        crate::test_support::fixture_dom(&document)
            .direct_text_content(label)
            .as_deref(),
        Some("authored")
    );
    assert_eq!(
        crate::test_support::fixture_dom(&document).direct_text_content(empty),
        None
    );
    assert_eq!(
        crate::test_support::fixture_dom(&document).nodes.len(),
        node_count,
        "a text write adds no node to the shared tree"
    );
    assert_eq!(state.nodes.len(), node_count);
}

#[test]
fn a_written_toggle_matches_checked_while_the_document_keeps_what_was_authored() {
    let mut dom = DomTree::new();
    let switch = dom.add_node(dom.root, "input");
    dom.nodes[switch as usize]
        .attributes
        .push(("type".to_owned(), "checkbox".to_owned()));
    dom.nodes[switch as usize]
        .attributes
        .push(("checked".to_owned(), "false".to_owned()));
    let mut state = mount_built(dom);
    let sheet = parse_stylesheet("input:checked { opacity: 0.5; }").expect("test css must parse");
    let opacity = |state: &MountedUIInstance| {
        StyleResolver::resolve(
            &state.view(),
            switch,
            None,
            std::slice::from_ref(&sheet),
            StyleContext::on(MediaEnvironment::default()),
        )
        .opacity
    };

    assert!(!state.is_checked(switch));
    assert_eq!(opacity(&state), 1.0);

    assert!(state.live_node_mut(switch).unwrap().set_value("checked", "true"));

    assert!(state.is_checked(switch));
    assert_eq!(
        opacity(&state),
        0.5,
        "the selector engine reads the mounted value, not the authored one"
    );
    assert_eq!(
        state.dom().node(switch).attribute("checked"),
        Some("false"),
        "the authored attribute is never rewritten"
    );
}

#[test]
fn a_state_a_surface_set_matches_while_the_document_authors_none() {
    let mut dom = DomTree::new();
    let panel = dom.add_node(dom.root, "div");
    let mut state = mount_built(dom);
    let sheet = parse_stylesheet("div:state(expanded) { opacity: 0.5; }").expect("test css must parse");
    let opacity = |state: &MountedUIInstance| {
        StyleResolver::resolve(
            &state.view(),
            panel,
            None,
            std::slice::from_ref(&sheet),
            StyleContext::on(MediaEnvironment::default()),
        )
        .opacity
    };
    let expanded = intern_custom_state("expanded");

    assert_eq!(opacity(&state), 1.0);

    assert!(state.live_node_mut(panel).unwrap().write_custom_state(expanded, true));
    assert!(state.custom_state_at(panel, expanded));
    assert_eq!(opacity(&state), 0.5, "the rule matches the state the surface set");
    assert!(
        state.dom().node(panel).attributes.is_empty(),
        "a custom state is never an authored attribute"
    );

    assert!(state.live_node_mut(panel).unwrap().write_custom_state(expanded, false));
    assert_eq!(opacity(&state), 1.0, "clearing the state unmatches the rule");
}

#[test]
fn setting_a_state_restyles_the_element_and_what_inherits_from_it() {
    let mut dom = DomTree::new();
    let panel = dom.add_node(dom.root, "div");
    let label = dom.add_node(panel, "span");
    let mut state = mount_built(dom);
    let expanded = intern_custom_state("expanded");
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }

    assert!(state.live_node_mut(panel).unwrap().write_custom_state(expanded, true));

    assert!(state.nodes[panel as usize].dirty.contains(DirtyFlags::STYLE_DIRTY));
    assert!(
        state.nodes[label as usize].dirty.contains(DirtyFlags::STYLE_DIRTY),
        "a rule the state matches inherits into the subtree"
    );
    assert!(
        !state.nodes[panel as usize].dirty.contains(DirtyFlags::LAYOUT_DIRTY),
        "a state costs a restyle, and what the restyle finds decides the rest"
    );

    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    assert!(
        !state.live_node_mut(panel).unwrap().write_custom_state(expanded, true),
        "setting a state that is already set is not a change"
    );
    assert!(state.nodes[panel as usize].dirty.is_empty());
}

#[test]
fn a_state_write_through_a_handle_is_refused_when_the_handle_names_nothing() {
    let document = Arc::new(crate::test_support::document(MARKUP));
    let mut first = MountedUIInstance::new(Arc::clone(&document), None);
    let mut second = MountedUIInstance::new(Arc::clone(&document), None);
    let panel = node(&first, "panel");
    let handle = first.identify(panel);
    let expanded = intern_custom_state("expanded");

    assert_eq!(first.write_custom_state(handle, expanded, true), Ok(true));
    assert_eq!(first.custom_state(handle, expanded), Ok(true));
    assert_eq!(
        second.write_custom_state(handle, expanded, true),
        Err(UIHandleRefusal::ForeignInstance)
    );
    assert_eq!(
        second.custom_state(handle, expanded),
        Err(UIHandleRefusal::ForeignInstance)
    );

    let mut remounted = MountedUIInstance::new(Arc::clone(&document), None);
    remounted.adopt_identity_of(&first);
    assert_eq!(
        remounted.write_custom_state(handle, expanded, true),
        Err(UIHandleRefusal::Stale)
    );
    assert!(
        remounted.nodes.iter().all(|node| node.custom_states.is_empty()),
        "a refused write stores nothing"
    );
    assert_eq!(
        first.custom_state(handle, UIStateId::NONE),
        Ok(false),
        "the reserved identity names no state anywhere"
    );
}

#[test]
fn mounted_dom_attributes_merges_authored_and_written_values() {
    let document = Arc::new(crate::test_support::document(
        r#"<!DOCTYPE html><html><body><div id="panel" data-a="one"></div></body></html>"#,
    ));
    let mut state = MountedUIInstance::new(document, None);
    let panel = node(&state, "panel");
    assert_eq!(
        state.view().attributes(panel),
        vec![("data-a".to_owned(), "one".to_owned())]
    );

    assert!(state.live_node_mut(panel).unwrap().set_value("data-a", "two"));
    assert!(state.live_node_mut(panel).unwrap().set_value("data-b", "three"));
    assert_eq!(
        state.view().attributes(panel),
        vec![
            ("data-a".to_owned(), "two".to_owned()),
            ("data-b".to_owned(), "three".to_owned()),
        ]
    );
}
