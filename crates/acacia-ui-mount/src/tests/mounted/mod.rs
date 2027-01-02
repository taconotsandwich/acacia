//! What a mount owns, and what it borrows.
//!
//! The document is shared and immutable; everything a canvas does to it lives
//! on the instance. These tests pin that line: two mounts of one document never
//! see each other's state, a write reaches the mount and not the document, and
//! a handle names a node of one mount of one canvas or nothing at all.

mod compiled;

use acacia_core::engine::EntityBits;
use acacia_ui_api::UIStateId;
use acacia_ui_core::DomTree;

use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{
    MediaEnvironment, PseudoState, StyleContext, StyleResolver, intern_custom_state, parse_stylesheet,
};

use super::*;

mod collection;
mod liveness;
mod parts;
mod select;
mod template_clone;
mod urls;

/// The document both mounts of these tests share.
const MARKUP: &str =
    r#"<!DOCTYPE html><html><body><div id="panel"><span id="label">authored</span></div></body></html>"#;

/// The node an authored id names.
fn node(world: &World, state: &MountedUIInstance, authored_id: &str) -> Entity {
    state
        .find_authored_node(world, authored_id)
        .expect("test document authors this id")
}

/// One mount of a document the runtime built itself, so a tag the authoring
/// surface does not publish can still be mounted.
fn mount_built(dom: DomTree) -> (World, MountedUIInstance) {
    let mut world = World::new();
    let canvas = world.spawn();
    let state = MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(crate::test_support::from_dom(dom, Vec::new())),
        None,
    );
    (world, state)
}

#[test]
fn two_mounts_of_one_document_keep_their_own_runtime_state() {
    let document = Arc::new(crate::test_support::document(MARKUP));
    let mut world = World::new();
    let canvas_a = world.spawn();
    let canvas_b = world.spawn();
    let mut first = MountedUIInstance::mount(&mut world, canvas_a, Arc::clone(&document), None);
    let second = MountedUIInstance::mount(&mut world, canvas_b, Arc::clone(&document), None);
    let panel = node(&world, &first, "panel");
    let label = node(&world, &first, "label");
    let panel_b = node(&world, &second, "panel");
    let label_b = node(&world, &second, "label");

    first.hovered_node = Some(panel);
    first.set_pseudo_state(&mut world, panel, PseudoState::HOVER);
    world
        .get_component_mut::<UILayoutState>(panel)
        .unwrap()
        .set_scroll_offset([0.0, 24.0]);
    assert_eq!(first.write_text_slot(&mut world, label, "written"), Ok(true));
    assert!(first.write_class_slot(&mut world, panel, "active", true));
    assert!(first.write_custom_state_slot(&mut world, panel, intern_custom_state("expanded"), true));
    assert!(first.set_value_slot(&mut world, panel, "data-open", "true"));

    // The other canvas mounted the same document and sees none of it.
    assert_eq!(second.hovered_node, None);
    assert_eq!(
        world.get::<UIControlState>(panel_b).unwrap().pseudo_state,
        PseudoState::empty()
    );
    assert_eq!(world.get::<UILayoutState>(panel_b).unwrap().scroll_offset(), [0.0, 0.0]);
    assert_eq!(second.direct_text_content(&world, label_b).as_deref(), Some("authored"));
    assert!(!second.classes_at(&world, panel_b).iter().any(|class| class == "active"));
    assert!(second.custom_states_at(&world, panel_b).is_empty());
    assert_eq!(second.value_at(&world, panel_b, "data-open"), None);

    // And the document itself still says what the author wrote.
    let doc_dom = crate::test_support::fixture_dom(&document);
    let doc_panel = doc_dom.query_selector("#panel").unwrap();
    let doc_label = doc_dom.query_selector("#label").unwrap();
    assert_eq!(doc_dom.direct_text_content(doc_label).as_deref(), Some("authored"));
    assert!(doc_dom.nodes[doc_panel as usize].classes.is_empty());
    assert!(doc_dom.nodes[doc_panel as usize].inline_style.is_empty());
    assert_eq!(doc_dom.node(doc_panel).attribute("data-open"), None);
}

#[test]
fn a_handle_from_before_a_remount_is_stale_and_the_new_one_resolves() {
    let mut world = World::new();
    let canvas = world.spawn();
    let first = MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(crate::test_support::document(MARKUP)),
        None,
    );
    let panel = node(&world, &first, "panel");
    let before = panel;
    assert_eq!(first.resolve(&world, before), Ok(panel));

    first.unmount(&mut world);
    let mut second = MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(crate::test_support::document(MARKUP)),
        None,
    );
    second.adopt_identity_of(&first);

    assert_eq!(
        second.resolve(&world, before),
        Err(UIHandleRefusal::Stale),
        "a handle from the mount this one replaced names nothing here"
    );
    let panel_after = node(&world, &second, "panel");
    let after = panel_after;
    assert_ne!(after, before, "the remount hands out a new generation");
    assert_eq!(second.resolve(&world, after), Ok(panel_after));
    assert_eq!(second.generation(), first.generation() + 1);
}

#[test]
fn a_handle_from_another_canvas_is_refused_as_foreign() {
    let document = Arc::new(crate::test_support::document(MARKUP));
    let mut world = World::new();
    let canvas_a = world.spawn();
    let canvas_b = world.spawn();
    let first = MountedUIInstance::mount(&mut world, canvas_a, Arc::clone(&document), None);
    let second = MountedUIInstance::mount(&mut world, canvas_b, Arc::clone(&document), None);
    let panel = node(&world, &first, "panel");
    let handle = panel;

    assert_eq!(
        second.resolve(&world, handle),
        Err(UIHandleRefusal::ForeignInstance),
        "the same document mounted twice is two sets of elements"
    );
    assert_eq!(first.resolve(&world, handle), Ok(panel));
    assert_eq!(
        first.resolve(&world, Entity::PLACEHOLDER),
        Err(UIHandleRefusal::ForeignInstance),
        "the reserved empty identity names nothing anywhere"
    );
    assert_eq!(first.element_handle(&world, "panel"), Some(handle));
    assert_eq!(first.element_handle(&world, "absent"), None);
}

#[test]
fn a_text_write_changes_the_mount_and_leaves_the_document_untouched() {
    let document = Arc::new(crate::test_support::document(
        r#"<!DOCTYPE html><html><body><span id="label">authored</span><div id="empty"></div></body></html>"#,
    ));
    let mut world = World::new();
    let canvas = world.spawn();
    let mut state = MountedUIInstance::mount(&mut world, canvas, Arc::clone(&document), None);
    let label = node(&world, &state, "label");
    let empty = node(&world, &state, "empty");
    let doc_dom = crate::test_support::fixture_dom(&document);
    let node_count = doc_dom.nodes.len();
    let doc_label = doc_dom.query_selector("#label").unwrap();
    let doc_empty = doc_dom.query_selector("#empty").unwrap();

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

    assert_eq!(state.write_text_slot(&mut world, label, "written"), Ok(true));
    assert_eq!(
        state.write_text_slot(&mut world, label, "written"),
        Ok(false),
        "writing what is already there is not a change"
    );
    assert_eq!(state.write_text_slot(&mut world, empty, "grown"), Ok(true));

    assert_eq!(state.direct_text_content(&world, label).as_deref(), Some("written"));
    assert_eq!(state.direct_text_content(&world, empty).as_deref(), Some("grown"));
    assert_eq!(doc_dom.direct_text_content(doc_label).as_deref(), Some("authored"));
    assert_eq!(doc_dom.direct_text_content(doc_empty), None);
    assert_eq!(
        doc_dom.nodes.len(),
        node_count,
        "a text write adds no node to the shared tree"
    );
    assert_eq!(state.node_count(&world), node_count);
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
    let (mut world, mut state) = mount_built(dom);
    let switch = state.query_selector(&world, "input").unwrap();
    let sheet = parse_stylesheet("input:checked { opacity: 0.5; }").expect("test css must parse");
    let opacity = |world: &World, state: &MountedUIInstance| {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        StyleResolver::resolve(
            &view,
            switch,
            None,
            std::slice::from_ref(&sheet),
            StyleContext::on(MediaEnvironment::default()),
        )
        .opacity
    };

    assert!(!state.is_checked(&world, switch));
    assert_eq!(opacity(&world, &state), 1.0);

    assert!(state.set_value_slot(&mut world, switch, "checked", "true"));

    assert!(state.is_checked(&world, switch));
    assert_eq!(
        opacity(&world, &state),
        0.5,
        "the selector engine reads the mounted value, not the authored one"
    );
    assert_eq!(
        world.get::<UIElement>(switch).unwrap().authored_attribute("checked"),
        Some("false"),
        "the authored attribute is never rewritten"
    );
}

#[test]
fn a_state_a_surface_set_matches_while_the_document_authors_none() {
    let mut dom = DomTree::new();
    let _panel = dom.add_node(dom.root, "div");
    let (mut world, mut state) = mount_built(dom);
    let panel = state.query_selector(&world, "div").unwrap();
    let sheet = parse_stylesheet("div:state(expanded) { opacity: 0.5; }").expect("test css must parse");
    let opacity = |world: &World, state: &MountedUIInstance| {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        StyleResolver::resolve(
            &view,
            panel,
            None,
            std::slice::from_ref(&sheet),
            StyleContext::on(MediaEnvironment::default()),
        )
        .opacity
    };
    let expanded = intern_custom_state("expanded");

    assert_eq!(opacity(&world, &state), 1.0);

    assert!(state.write_custom_state_slot(&mut world, panel, expanded, true));
    assert!(state.custom_state_at(&world, panel, expanded));
    assert_eq!(
        opacity(&world, &state),
        0.5,
        "the rule matches the state the surface set"
    );
    assert!(
        world.get::<UIElement>(panel).unwrap().authored_attributes.is_empty(),
        "a custom state is never an authored attribute"
    );

    assert!(state.write_custom_state_slot(&mut world, panel, expanded, false));
    assert_eq!(opacity(&world, &state), 1.0, "clearing the state unmatches the rule");
}

#[test]
fn setting_a_state_restyles_the_element_and_what_inherits_from_it() {
    let mut dom = DomTree::new();
    let panel = dom.add_node(dom.root, "div");
    dom.add_node(panel, "span");
    let (mut world, mut state) = mount_built(dom);
    let panel = state.query_selector(&world, "div").unwrap();
    let label = state.query_selector(&world, "span").unwrap();
    let expanded = intern_custom_state("expanded");
    for entity in collect_pre_order(&world, state.root()) {
        state.clear_dirty(&mut world, entity, DirtyFlags::all());
    }

    assert!(state.write_custom_state_slot(&mut world, panel, expanded, true));

    assert!(
        world
            .get::<UILayoutState>(panel)
            .unwrap()
            .dirty()
            .contains(DirtyFlags::STYLE_DIRTY)
    );
    assert!(
        world
            .get::<UILayoutState>(label)
            .unwrap()
            .dirty()
            .contains(DirtyFlags::STYLE_DIRTY),
        "a rule the state matches inherits into the subtree"
    );
    assert!(
        !world
            .get::<UILayoutState>(panel)
            .unwrap()
            .dirty()
            .contains(DirtyFlags::LAYOUT_DIRTY),
        "a state costs a restyle, and what the restyle finds decides the rest"
    );

    for entity in collect_pre_order(&world, state.root()) {
        state.clear_dirty(&mut world, entity, DirtyFlags::all());
    }
    assert!(
        !state.write_custom_state_slot(&mut world, panel, expanded, true),
        "setting a state that is already set is not a change"
    );
    assert!(world.get::<UILayoutState>(panel).unwrap().dirty().is_empty());
}

#[test]
fn a_state_write_through_a_handle_is_refused_when_the_handle_names_nothing() {
    let document = Arc::new(crate::test_support::document(MARKUP));
    let mut world = World::new();
    let canvas_a = world.spawn();
    let canvas_b = world.spawn();
    let mut first = MountedUIInstance::mount(&mut world, canvas_a, Arc::clone(&document), None);
    let mut second = MountedUIInstance::mount(&mut world, canvas_b, Arc::clone(&document), None);
    let panel = node(&world, &first, "panel");
    let handle = panel;
    let expanded = intern_custom_state("expanded");

    assert_eq!(first.write_custom_state(&mut world, handle, expanded, true), Ok(true));
    assert_eq!(first.custom_state(&world, handle, expanded), Ok(true));
    assert_eq!(
        first.custom_state(&world, handle, UIStateId::NONE),
        Ok(false),
        "the reserved identity names no state anywhere"
    );
    assert_eq!(
        second.write_custom_state(&mut world, handle, expanded, true),
        Err(UIHandleRefusal::ForeignInstance)
    );
    assert_eq!(
        second.custom_state(&world, handle, expanded),
        Err(UIHandleRefusal::ForeignInstance)
    );

    first.unmount(&mut world);
    let mut remounted = MountedUIInstance::mount(&mut world, canvas_a, Arc::clone(&document), None);
    remounted.adopt_identity_of(&first);
    assert_eq!(
        remounted.write_custom_state(&mut world, handle, expanded, true),
        Err(UIHandleRefusal::Stale)
    );
    assert!(
        collect_pre_order(&world, remounted.root())
            .into_iter()
            .all(|entity| remounted.custom_states_at(&world, entity).is_empty()),
        "a refused write stores nothing"
    );
}

#[test]
fn mounted_dom_attributes_merges_authored_and_written_values() {
    let document = Arc::new(crate::test_support::document(
        r#"<!DOCTYPE html><html><body><div id="panel" data-a="one"></div></body></html>"#,
    ));
    let mut world = World::new();
    let canvas = world.spawn();
    let mut state = MountedUIInstance::mount(&mut world, canvas, document, None);
    let panel = node(&world, &state, "panel");
    assert_eq!(
        UIWorldViews::new(&world).tree(&state).attributes(panel),
        vec![("data-a".to_owned(), "one".to_owned())]
    );

    assert!(state.set_value_slot(&mut world, panel, "data-a", "two"));
    assert!(state.set_value_slot(&mut world, panel, "data-b", "three"));
    assert_eq!(
        UIWorldViews::new(&world).tree(&state).attributes(panel),
        vec![
            ("data-a".to_owned(), "two".to_owned()),
            ("data-b".to_owned(), "three".to_owned()),
        ]
    );
}
