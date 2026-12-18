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
fn mount() -> MountedUIInstance {
    let mut state = MountedUIInstance::new(Arc::new(crate::test_support::document(MARKUP)), None);
    for i in 0..state.nodes.len() {
        let style = computed_to_taffy(&state.nodes[i].computed_style);
        let taffy_node = state.layout_tree.add_node(style, i as u32);
        state.nodes[i].taffy_node = Some(taffy_node);
    }
    for i in 0..state.nodes.len() {
        let parent = state.nodes[i].taffy_node.expect("every node has one");
        for child in crate::test_support::fixture_dom(&state.document).nodes[i]
            .children
            .clone()
        {
            let child_node = state.nodes[child as usize].taffy_node.expect("every node has one");
            state.layout_tree.add_child(parent, child_node);
        }
    }
    let root = state.root();
    let root_node = state.nodes[root as usize].taffy_node.expect("every node has one");
    state.layout_tree.set_root(root_node);
    state
}

/// The node an authored id names.
fn node(state: &MountedUIInstance, authored_id: &str) -> u32 {
    state
        .find_authored_node(authored_id)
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
fn position(state: &MountedUIInstance, parent: u32, child: taffy::NodeId) -> Option<usize> {
    let parent_node = state.nodes[parent as usize].taffy_node?;
    state
        .layout_tree
        .children(parent_node)
        .iter()
        .position(|node| *node == child)
}

#[test]
fn a_derived_box_brackets_its_owners_own_children() {
    let mut state = mount();
    let panel = node(&state, "panel");
    let label = node(&state, "label");
    let label_node = state.nodes[label as usize].taffy_node.expect("mounted");

    assert!(
        state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::After, Some(content("after")))
    );
    assert!(
        state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, Some(content("before")))
    );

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

    assert_eq!(position(&state, panel, before), Some(0));
    assert_eq!(position(&state, panel, label_node), Some(1));
    assert_eq!(
        position(&state, panel, after),
        Some(2),
        "the authored child keeps the place the document gave it"
    );
}

#[test]
fn a_derived_box_is_no_document_node() {
    let mut state = mount();
    let panel = node(&state, "panel");
    let node_count = state.node_count();
    let handles: Vec<_> = (0..node_count as u32).map(|i| state.identify(i)).collect();
    let queries = ["div", "span", "#panel", "#label"];
    let answers: Vec<_> = queries
        .iter()
        .map(|selector| state.dom().query_selector(selector))
        .collect();
    let children = state.view().child_count(panel);

    assert!(
        state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, Some(content("mark")))
    );

    assert_eq!(
        state.node_count(),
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
            .map(|selector| state.dom().query_selector(selector))
            .collect::<Vec<_>>(),
        answers,
        "a query answers with the document's nodes and no others"
    );
    assert_eq!(
        state.view().child_count(panel),
        children,
        "the owner has the children the document gave it and no more"
    );
    // Every identity the mount hands out still resolves to the node it named,
    // and the mount hands out no others: a derived box has no handle to hold.
    let after: Vec<_> = (0..state.node_count() as u32).map(|i| state.identify(i)).collect();
    assert_eq!(handles, after);
    for (index, handle) in after.iter().enumerate() {
        assert_eq!(state.resolve(*handle), Ok(index as u32));
    }
    assert_eq!(state.find_authored_node("mark"), None);
    assert_eq!(state.element_handle("mark"), None);
}

#[test]
fn a_style_that_derives_no_content_derives_no_box() {
    let mut state = mount();
    let panel = node(&state, "panel");

    assert!(
        !state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, None)
    );
    assert!(
        !state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, Some(ComputedStyle::default()))
    );
    assert!(state.generated.get(panel, PseudoElement::Before).is_none());
}

#[test]
fn a_text_node_derives_no_box() {
    let mut state = mount();
    let label = node(&state, "label");
    let text = crate::test_support::fixture_dom(&state.document).nodes[label as usize].children[0];
    assert!(crate::test_support::fixture_dom(&state.document).nodes[text as usize].is_text());

    assert!(
        !state
            .live_node_mut(text)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, Some(content("mark")))
    );
    assert!(state.generated.get(text, PseudoElement::Before).is_none());
}

#[test]
fn a_box_that_stops_being_derived_leaves_the_layout_tree() {
    let mut state = mount();
    let panel = node(&state, "panel");
    let panel_node = state.nodes[panel as usize].taffy_node.expect("mounted");
    let children = state.layout_tree.children(panel_node).len();

    assert!(
        state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, Some(content("mark")))
    );
    assert_eq!(state.layout_tree.children(panel_node).len(), children + 1);

    state.nodes[panel as usize].dirty = DirtyFlags::empty();
    assert!(
        state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, None)
    );

    assert!(state.generated.get(panel, PseudoElement::Before).is_none());
    assert_eq!(
        state.layout_tree.children(panel_node).len(),
        children,
        "the owner is left with the children the document gave it"
    );
    assert!(
        state.nodes[panel as usize]
            .dirty
            .contains(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY)
    );
}

#[test]
fn a_derived_box_that_is_restyled_keeps_its_layout_node() {
    let mut state = mount();
    let panel = node(&state, "panel");

    assert!(
        state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, Some(content("mark")))
    );
    let taffy_node = state
        .generated
        .get(panel, PseudoElement::Before)
        .expect("derived")
        .taffy_node;

    state.nodes[panel as usize].dirty = DirtyFlags::empty();
    assert!(
        !state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, Some(content("mark"))),
        "a style that says the same thing changes nothing"
    );
    assert_eq!(
        state.nodes[panel as usize].dirty,
        DirtyFlags::empty(),
        "and costs nothing"
    );

    assert!(
        state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, Some(content("other")))
    );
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
        state.nodes[panel as usize]
            .dirty
            .contains(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY)
    );
}

#[test]
fn a_derived_box_carries_its_own_style_into_the_layout_tree() {
    let mut state = mount();
    let panel = node(&state, "panel");
    let mut style = content("mark");
    style.display = Display::None;

    assert!(
        state
            .live_node_mut(panel)
            .unwrap()
            .reconcile_generated_box(PseudoElement::Before, Some(style.clone()))
    );
    let derived = state.generated.get(panel, PseudoElement::Before).expect("derived");
    assert_eq!(derived.computed_style.display, Display::None);
    assert_eq!(
        derived.computed_style.content.text(),
        Some("mark"),
        "the content the box exists because of is the box's own"
    );
}
