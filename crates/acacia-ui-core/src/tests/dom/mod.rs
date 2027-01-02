//! The authored element and text tree.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ui_style::DomAccess;

use crate::dom::{DomNodeKind, DomTree, content_matches};

/// `<html><label>score</label></html>`.
fn labelled() -> DomTree {
    let mut tree = DomTree::new();
    let label = tree.add_node(tree.root, "label");
    tree.add_text(label, "score");
    tree
}

#[test]
fn text_is_added_under_its_parent_and_is_text() {
    let mut tree = DomTree::new();
    let label = tree.add_node(tree.root, "label");
    let text = tree.add_text(label, "score");

    assert_eq!(text, 2, "the new node's index");
    assert_eq!(tree.node(text).text(), Some("score"));
    assert_eq!(tree.node(text).parent, Some(label));
    assert!(tree.node(text).is_text());
    assert!(!tree.node(label).is_text());
    assert_eq!(tree.direct_text_nodes(label).collect::<Vec<_>>(), [text]);
    assert_eq!(tree.direct_text_content(label).as_deref(), Some("score"));
    assert_eq!(tree.direct_text_content(tree.root), None);
}

#[test]
fn two_trees_match_only_when_they_say_the_same_thing() {
    assert!(content_matches(&labelled(), &labelled()));

    let mut reworded = labelled();
    reworded.node_mut(2).kind = DomNodeKind::Text("lives".into());
    assert!(!content_matches(&labelled(), &reworded));

    let mut retagged = labelled();
    retagged.node_mut(1).tag = "span".into();
    assert!(!content_matches(&labelled(), &retagged));

    let mut rerooted = labelled();
    rerooted.root = 1;
    assert!(!content_matches(&labelled(), &rerooted));
}

#[test]
fn an_element_has_content_when_it_holds_an_element_or_some_text() {
    let mut tree = DomTree::new();
    let holder = tree.add_node(tree.root, "div");
    tree.add_node(holder, "span");
    let worded = tree.add_node(tree.root, "p");
    tree.add_text(worded, "hi");
    let blank = tree.add_node(tree.root, "p");
    tree.add_text(blank, "");
    let bare = tree.add_node(tree.root, "p");

    assert!(tree.has_content(Entity::new(holder, 1)));
    assert!(tree.has_content(Entity::new(worded, 1)));
    assert!(!tree.has_content(Entity::new(blank, 1)));
    assert!(!tree.has_content(Entity::new(bare, 1)));
}
