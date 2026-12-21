//! Derived boxes exist for their owner and for nothing else.
//!
//! These tests pin both halves of what a `::before` or `::after` box is. It is
//! a box: it has a style, it is a child of its owner in the layout tree, and it
//! sits at the end of its owner's children that its slot names. And it is not a
//! node: the document is the same length with one as without, no query answers
//! with it, no handle names it, and the identity a handle carries never resolves
//! to one.

use std::sync::Arc;

use acacia_ui_style::{Display, DomAccess, GeneratedContent};

use super::*;

/// The document these tests mount.
const MARKUP: &str =
    r#"<!DOCTYPE html><html><body><div id="panel"><span id="label">authored</span></div></body></html>"#;

/// One mount of `MARKUP`, wired the way a canvas wires it: a layout node per
/// document node, parented as the document parents them.
fn mount() -> (World, MountedUIInstance) {
    let mut world = World::new();
    let canvas = world.spawn();
    let mut state = MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(crate::test_support::document(MARKUP)),
        None,
    );
    let entities = crate::ecs_dom::collect_pre_order(&world, state.root());
    for &entity in &entities {
        let style = computed_to_taffy(&state.style(&world, entity));
        let taffy_node = state.layout_tree.add_node(style, entity);
        world
            .get_component_mut::<UILayoutState>(entity)
            .expect("live UI entity")
            .taffy_node = Some(taffy_node);
    }
    for &entity in &entities {
        let parent = world
            .get::<UILayoutState>(entity)
            .expect("live UI entity")
            .taffy_node
            .expect("every node has one");
        for child in crate::ecs_dom::ui_children(&world, entity) {
            let child_node = world
                .get::<UILayoutState>(child)
                .expect("live UI entity")
                .taffy_node
                .expect("every node has one");
            state.layout_tree.add_child(parent, child_node);
        }
    }
    let root = state.root();
    let root_node = world
        .get::<UILayoutState>(root)
        .expect("live root entity")
        .taffy_node
        .expect("every node has one");
    state.layout_tree.set_root(root_node);
    (world, state)
}

/// The node an authored id names.
fn node(world: &World, state: &MountedUIInstance, authored_id: &str) -> Entity {
    state
        .find_authored_node(world, authored_id)
        .expect("test document authors this id")
}

/// A style that derives a box, carrying `text` as its content.
fn content(text: &str) -> ComputedStyle {
    ComputedStyle {
        content: GeneratedContent::Text(text.to_owned()),
        ..ComputedStyle::default()
    }
}

/// Where `child` sits among `parent`'s layout children.
fn position(world: &World, state: &MountedUIInstance, parent: Entity, child: taffy::NodeId) -> Option<usize> {
    let parent_node = world.get::<UILayoutState>(parent)?.taffy_node?;
    state
        .layout_tree
        .children(parent_node)
        .iter()
        .position(|node| *node == child)
}

#[test]
fn a_derived_box_brackets_its_owners_own_children() {
    let (mut world, mut state) = mount();
    let panel = node(&world, &state, "panel");
    let label = node(&world, &state, "label");
    let label_node = world.get::<UILayoutState>(label).unwrap().taffy_node.expect("mounted");

    assert!(state.reconcile_generated_box(&mut world, panel, PseudoElement::After, Some(content("after")),));
    assert!(state.reconcile_generated_box(&mut world, panel, PseudoElement::Before, Some(content("before")),));

    let before = state
        .generated
        .get(panel, PseudoElement::Before)
        .expect("the box was derived")
        .taffy_node;
    let after = state
        .generated
        .get(panel, PseudoElement::After)
        .expect("the box was derived")
        .taffy_node;

    assert_eq!(position(&world, &state, panel, before), Some(0));
    assert_eq!(position(&world, &state, panel, label_node), Some(1));
    assert_eq!(
        position(&world, &state, panel, after),
        Some(2),
        "the authored child keeps the place the document gave it"
    );
}

#[test]
fn a_derived_box_is_no_document_node() {
    let (mut world, mut state) = mount();
    let panel = node(&world, &state, "panel");
    let entities = crate::ecs_dom::collect_pre_order(&world, state.root());
    let node_count = state.node_count(&world);
    let handles: Vec<_> = entities.iter().map(|&e| state.identify(e)).collect();
    let queries = ["div", "span", "#panel", "#label"];
    let answers: Vec<_> = queries
        .iter()
        .map(|selector| state.query_selector(&world, selector))
        .collect();
    let children = crate::ecs_dom::UIWorldViews::new(&world)
        .tree(&state)
        .child_count(panel);

    assert!(state.reconcile_generated_box(&mut world, panel, PseudoElement::Before, Some(content("mark")),));

    assert_eq!(
        state.node_count(&world),
        node_count,
        "the document is the same length with a derived box as without one"
    );
    assert_eq!(
        crate::test_support::fixture_dom(&state.document).nodes.len(),
        node_count
    );
    assert_eq!(
        queries
            .iter()
            .map(|selector| state.query_selector(&world, selector))
            .collect::<Vec<_>>(),
        answers,
        "a query answers with the document's nodes and no others"
    );
    assert_eq!(
        crate::ecs_dom::UIWorldViews::new(&world)
            .tree(&state)
            .child_count(panel),
        children,
        "the owner has the children the document gave it and no more"
    );
    // Every identity the mount hands out still resolves to the node it named,
    // and the mount hands out no others: a derived box has no handle to hold.
    let after_entities = crate::ecs_dom::collect_pre_order(&world, state.root());
    let after: Vec<_> = after_entities.iter().map(|&e| state.identify(e)).collect();
    assert_eq!(handles, after);
    for (&entity, handle) in after_entities.iter().zip(after.iter()) {
        assert_eq!(state.resolve(&world, *handle), Ok(entity));
    }
    assert_eq!(state.find_authored_node(&world, "mark"), None);
    assert_eq!(state.element_handle(&world, "mark"), None);
}

#[test]
fn a_style_that_derives_no_content_derives_no_box() {
    let (mut world, mut state) = mount();
    let panel = node(&world, &state, "panel");

    assert!(!state.reconcile_generated_box(&mut world, panel, PseudoElement::Before, None));
    assert!(!state.reconcile_generated_box(&mut world, panel, PseudoElement::Before, Some(ComputedStyle::default()),));
    assert!(state.generated.get(panel, PseudoElement::Before).is_none());
}

#[test]
fn a_text_node_derives_no_box() {
    let (mut world, mut state) = mount();
    let label = node(&world, &state, "label");
    let text = crate::ecs_dom::ui_children(&world, label)[0];
    assert!(world.get::<crate::components::UIText>(text).is_some());

    assert!(!state.reconcile_generated_box(&mut world, text, PseudoElement::Before, Some(content("mark")),));
    assert!(state.generated.get(text, PseudoElement::Before).is_none());
}

#[test]
fn a_box_that_stops_being_derived_leaves_the_layout_tree() {
    let (mut world, mut state) = mount();
    let panel = node(&world, &state, "panel");
    let panel_node = world.get::<UILayoutState>(panel).unwrap().taffy_node.expect("mounted");
    let children = state.layout_tree.children(panel_node).len();

    assert!(state.reconcile_generated_box(&mut world, panel, PseudoElement::Before, Some(content("mark")),));
    assert_eq!(state.layout_tree.children(panel_node).len(), children + 1);

    world.get_component_mut::<UILayoutState>(panel).unwrap().dirty = DirtyFlags::empty();
    assert!(state.reconcile_generated_box(&mut world, panel, PseudoElement::Before, None));

    assert!(state.generated.get(panel, PseudoElement::Before).is_none());
    assert_eq!(
        state.layout_tree.children(panel_node).len(),
        children,
        "the owner is left with the children the document gave it"
    );
    assert!(
        world
            .get::<UILayoutState>(panel)
            .unwrap()
            .dirty
            .contains(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY)
    );
}

#[test]
fn a_derived_box_that_is_restyled_keeps_its_layout_node() {
    let (mut world, mut state) = mount();
    let panel = node(&world, &state, "panel");

    assert!(state.reconcile_generated_box(&mut world, panel, PseudoElement::Before, Some(content("mark")),));
    let taffy_node = state
        .generated
        .get(panel, PseudoElement::Before)
        .expect("derived")
        .taffy_node;

    world.get_component_mut::<UILayoutState>(panel).unwrap().dirty = DirtyFlags::empty();
    assert!(
        !state.reconcile_generated_box(&mut world, panel, PseudoElement::Before, Some(content("mark")),),
        "a style that says the same thing changes nothing"
    );
    assert_eq!(
        world.get::<UILayoutState>(panel).unwrap().dirty,
        DirtyFlags::empty(),
        "and costs nothing"
    );

    assert!(state.reconcile_generated_box(&mut world, panel, PseudoElement::Before, Some(content("other")),));
    assert_eq!(
        state
            .generated
            .get(panel, PseudoElement::Before)
            .expect("derived")
            .taffy_node,
        taffy_node,
        "the box is the same box, restyled"
    );
    assert!(
        world
            .get::<UILayoutState>(panel)
            .unwrap()
            .dirty
            .contains(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY)
    );
}

#[test]
fn a_derived_box_carries_its_own_style_into_the_layout_tree() {
    let (mut world, mut state) = mount();
    let panel = node(&world, &state, "panel");
    let mut style = content("mark");
    style.display = Display::None;

    assert!(state.reconcile_generated_box(&mut world, panel, PseudoElement::Before, Some(style.clone()),));
    let derived = state.generated.get(panel, PseudoElement::Before).expect("derived");
    assert_eq!(derived.computed_style.display, Display::None);
    assert_eq!(
        derived.computed_style.content.text(),
        Some("mark"),
        "the content the box exists because of is the box's own"
    );
}
