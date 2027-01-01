use super::*;
use crate::PRIMARY_WINDOW_ID;
use acacia_core::engine::window_id_from_raw;

fn node(id: u64, role: WindowAccessibilityRole) -> WindowAccessibilityNode {
    WindowAccessibilityNode {
        table: None,
        level: None,
        id: WindowAccessibilityNodeId(id),
        role,
        name: None,
        description: None,
        value: WindowAccessibilityValue::None,
        bounds: [0.0, 0.0, 0.0, 0.0],
        active_descendant: None,
        children: Vec::new(),
        modal: false,
        disabled: false,
        read_only: false,
        selected: false,
        expanded: None,
        orientation: None,
        text_run: None,
        text_selection: None,
        actions: WindowAccessibilityActions::default(),
    }
}

fn tree(nodes: Vec<WindowAccessibilityNode>) -> WindowAccessibilityTree {
    WindowAccessibilityTree {
        root: nodes.first().map(|node| node.id),
        focus: None,
        nodes,
    }
}

#[test]
fn the_first_publish_tells_the_platform_everything() {
    let mut exchange = WindowAccessibility::default();
    exchange.publish(
        PRIMARY_WINDOW_ID,
        tree(vec![
            node(1, WindowAccessibilityRole::Window),
            node(2, WindowAccessibilityRole::Button),
        ]),
    );

    let update = exchange
        .take_update(PRIMARY_WINDOW_ID)
        .expect("a window that has published has something to say");
    assert_eq!(update.root, Some(WindowAccessibilityNodeId(1)));
    assert_eq!(update.changed.len(), 2);
    assert!(update.removed.is_empty());

    // Taking it clears it: an adapter is told once.
    assert_eq!(exchange.take_update(PRIMARY_WINDOW_ID), None);
}

#[test]
fn republishing_the_same_meaning_tells_the_platform_nothing() {
    let mut exchange = WindowAccessibility::default();
    let stated = tree(vec![
        node(1, WindowAccessibilityRole::Window),
        node(2, WindowAccessibilityRole::Button),
    ]);
    exchange.publish(PRIMARY_WINDOW_ID, stated.clone());
    exchange.take_update(PRIMARY_WINDOW_ID);

    exchange.publish(PRIMARY_WINDOW_ID, stated);
    assert_eq!(exchange.take_update(PRIMARY_WINDOW_ID), None);
}

#[test]
fn only_the_node_that_changed_is_sent_again() {
    let mut exchange = WindowAccessibility::default();
    exchange.publish(
        PRIMARY_WINDOW_ID,
        tree(vec![
            node(1, WindowAccessibilityRole::Window),
            node(2, WindowAccessibilityRole::CheckBox),
            node(3, WindowAccessibilityRole::Label),
        ]),
    );
    exchange.take_update(PRIMARY_WINDOW_ID);

    let mut toggled = node(2, WindowAccessibilityRole::CheckBox);
    toggled.value = WindowAccessibilityValue::Toggle(true);
    exchange.publish(
        PRIMARY_WINDOW_ID,
        tree(vec![
            node(1, WindowAccessibilityRole::Window),
            toggled.clone(),
            node(3, WindowAccessibilityRole::Label),
        ]),
    );

    let update = exchange
        .take_update(PRIMARY_WINDOW_ID)
        .expect("a changed node is a change");
    assert_eq!(update.changed, vec![toggled]);
    assert!(update.removed.is_empty());
}

#[test]
fn a_node_that_is_gone_is_named_as_gone() {
    let mut exchange = WindowAccessibility::default();
    exchange.publish(
        PRIMARY_WINDOW_ID,
        tree(vec![
            node(1, WindowAccessibilityRole::Window),
            node(2, WindowAccessibilityRole::Button),
        ]),
    );
    exchange.take_update(PRIMARY_WINDOW_ID);

    exchange.publish(PRIMARY_WINDOW_ID, tree(vec![node(1, WindowAccessibilityRole::Window)]));
    let update = exchange.take_update(PRIMARY_WINDOW_ID).expect("a removal is a change");
    assert!(update.changed.is_empty());
    assert_eq!(update.removed, vec![WindowAccessibilityNodeId(2)]);
}

#[test]
fn moving_focus_alone_is_still_worth_telling() {
    let mut exchange = WindowAccessibility::default();
    let mut stated = tree(vec![
        node(1, WindowAccessibilityRole::Window),
        node(2, WindowAccessibilityRole::TextInput),
    ]);
    exchange.publish(PRIMARY_WINDOW_ID, stated.clone());
    exchange.take_update(PRIMARY_WINDOW_ID);

    stated.focus = Some(WindowAccessibilityNodeId(2));
    exchange.publish(PRIMARY_WINDOW_ID, stated);
    let update = exchange
        .take_update(PRIMARY_WINDOW_ID)
        .expect("where focus sits is a platform fact");
    assert_eq!(update.focus, Some(WindowAccessibilityNodeId(2)));
    assert!(update.is_empty(), "no node itself changed");
}

#[test]
fn a_change_nobody_read_is_kept_for_whoever_reads_next() {
    let mut exchange = WindowAccessibility::default();
    exchange.publish(PRIMARY_WINDOW_ID, tree(vec![node(1, WindowAccessibilityRole::Window)]));
    exchange.publish(
        PRIMARY_WINDOW_ID,
        tree(vec![
            node(1, WindowAccessibilityRole::Window),
            node(2, WindowAccessibilityRole::Button),
        ]),
    );

    let update = exchange
        .take_update(PRIMARY_WINDOW_ID)
        .expect("two frames of change are still a change");
    assert_eq!(update.changed.len(), 2, "both frames are carried");
}

#[test]
fn unread_updates_publish_each_node_once_with_its_latest_children() {
    let mut exchange = WindowAccessibility::default();
    let mut root = node(1, WindowAccessibilityRole::Window);
    root.children = vec![WindowAccessibilityNodeId(2)];
    let child = node(2, WindowAccessibilityRole::Button);
    exchange.publish(PRIMARY_WINDOW_ID, tree(vec![root.clone(), child.clone()]));
    exchange.resend(PRIMARY_WINDOW_ID);
    root.name = Some("resized window".into());
    exchange.publish(PRIMARY_WINDOW_ID, tree(vec![root.clone(), child.clone()]));

    let update = exchange.take_update(PRIMARY_WINDOW_ID).unwrap();
    assert_eq!(update.changed, vec![root, child]);
    assert!(update.removed.is_empty());
}

#[test]
fn unread_reparenting_and_removal_only_publish_the_final_tree() {
    let mut exchange = WindowAccessibility::default();
    let mut root = node(1, WindowAccessibilityRole::Window);
    root.children = vec![WindowAccessibilityNodeId(2), WindowAccessibilityNodeId(3)];
    let mut group = node(2, WindowAccessibilityRole::Group);
    let child = node(3, WindowAccessibilityRole::Button);
    exchange.publish(
        PRIMARY_WINDOW_ID,
        tree(vec![root.clone(), group.clone(), child.clone()]),
    );
    exchange.take_update(PRIMARY_WINDOW_ID);

    root.children.pop();
    group.children.push(child.id);
    exchange.publish(
        PRIMARY_WINDOW_ID,
        tree(vec![root.clone(), group.clone(), child.clone()]),
    );
    group.children.clear();
    exchange.publish(PRIMARY_WINDOW_ID, tree(vec![root.clone(), group.clone()]));
    let update = exchange.take_update(PRIMARY_WINDOW_ID).unwrap();
    assert_eq!(update.changed, vec![root.clone(), group.clone()]);
    assert_eq!(update.removed, vec![child.id]);

    group.children.push(child.id);
    exchange.publish(
        PRIMARY_WINDOW_ID,
        tree(vec![root.clone(), group.clone(), child.clone()]),
    );
    group.children.clear();
    exchange.publish(PRIMARY_WINDOW_ID, tree(vec![root.clone(), group.clone()]));
    group.children.push(child.id);
    exchange.publish(PRIMARY_WINDOW_ID, tree(vec![root, group.clone(), child.clone()]));
    let update = exchange.take_update(PRIMARY_WINDOW_ID).unwrap();
    assert_eq!(update.changed, vec![group, child]);
    assert!(update.removed.is_empty());
}

#[test]
fn each_window_keeps_its_own_meaning() {
    let second = window_id_from_raw(1);
    let mut exchange = WindowAccessibility::default();
    exchange.publish(PRIMARY_WINDOW_ID, tree(vec![node(1, WindowAccessibilityRole::Window)]));
    exchange.publish(second, tree(vec![node(2, WindowAccessibilityRole::Window)]));

    assert_eq!(
        exchange
            .take_update(PRIMARY_WINDOW_ID)
            .expect("the primary published")
            .changed,
        vec![node(1, WindowAccessibilityRole::Window)]
    );
    assert_eq!(
        exchange.take_update(second).expect("the second published").changed,
        vec![node(2, WindowAccessibilityRole::Window)]
    );
    assert_eq!(exchange.take_update(window_id_from_raw(9)), None);
}

#[test]
fn what_the_platform_asked_is_read_once_in_order() {
    let mut exchange = WindowAccessibility::default();
    assert!(!exchange.has_actions());

    exchange.request(
        PRIMARY_WINDOW_ID,
        WindowAccessibilityNodeId(2),
        WindowAccessibilityRequest::Focus,
    );
    exchange.request(
        PRIMARY_WINDOW_ID,
        WindowAccessibilityNodeId(2),
        WindowAccessibilityRequest::SetText("hi".to_owned()),
    );
    assert!(exchange.has_actions());

    let asked = exchange.take_actions();
    assert_eq!(
        asked.iter().map(|action| action.request.clone()).collect::<Vec<_>>(),
        vec![
            WindowAccessibilityRequest::Focus,
            WindowAccessibilityRequest::SetText("hi".to_owned()),
        ]
    );
    assert!(exchange.take_actions().is_empty());
}

#[test]
fn a_window_that_is_gone_takes_its_meaning_with_it() {
    let mut exchange = WindowAccessibility::default();
    exchange.publish(PRIMARY_WINDOW_ID, tree(vec![node(1, WindowAccessibilityRole::Window)]));
    exchange.request(
        PRIMARY_WINDOW_ID,
        WindowAccessibilityNodeId(1),
        WindowAccessibilityRequest::Invoke,
    );

    exchange.forget(PRIMARY_WINDOW_ID);
    assert_eq!(exchange.take_update(PRIMARY_WINDOW_ID), None);
    assert!(exchange.take_actions().is_empty());
}

#[test]
fn a_window_is_held_from_its_first_statement_until_it_is_forgotten() {
    let mut exchange = WindowAccessibility::default();
    assert!(!exchange.holds(PRIMARY_WINDOW_ID), "nothing was stated yet");

    exchange.publish(PRIMARY_WINDOW_ID, tree(Vec::new()));
    assert!(
        exchange.holds(PRIMARY_WINDOW_ID),
        "a window that means nothing was stated too"
    );
    assert!(!exchange.holds(window_id_from_raw(7)), "each window is held on its own");
    exchange.take_update(PRIMARY_WINDOW_ID);
    assert!(exchange.holds(PRIMARY_WINDOW_ID), "reading an update drops nothing");

    exchange.forget(PRIMARY_WINDOW_ID);
    assert!(!exchange.holds(PRIMARY_WINDOW_ID));
}

#[test]
fn a_client_that_has_just_started_listening_is_told_the_whole_tree() {
    let mut exchange = WindowAccessibility::default();
    let mut stated = tree(vec![
        node(1, WindowAccessibilityRole::Window),
        node(2, WindowAccessibilityRole::Button),
    ]);
    stated.focus = Some(WindowAccessibilityNodeId(2));
    exchange.publish(PRIMARY_WINDOW_ID, stated);
    exchange.take_update(PRIMARY_WINDOW_ID);

    exchange.resend(PRIMARY_WINDOW_ID);
    let update = exchange
        .take_update(PRIMARY_WINDOW_ID)
        .expect("a listener that holds nothing has everything to learn");
    assert_eq!(update.changed.len(), 2);
    assert_eq!(update.root, Some(WindowAccessibilityNodeId(1)));
    assert_eq!(update.focus, Some(WindowAccessibilityNodeId(2)));

    // And once said, it is not said again.
    assert_eq!(exchange.take_update(PRIMARY_WINDOW_ID), None);
}

#[test]
fn changing_text_selection_or_text_run_publishes_only_that_node() {
    let mut exchange = WindowAccessibility::default();
    let mut input = node(2, WindowAccessibilityRole::TextInput);
    input.children = vec![WindowAccessibilityNodeId(3)];
    input.text_selection = Some(WindowAccessibilityTextSelection {
        anchor: WindowAccessibilityTextPosition {
            node: WindowAccessibilityNodeId(3),
            character_index: 0,
        },
        focus: WindowAccessibilityTextPosition {
            node: WindowAccessibilityNodeId(3),
            character_index: 0,
        },
    });
    let mut run = node(3, WindowAccessibilityRole::TextRun);
    run.value = WindowAccessibilityValue::Text("hi".into());
    run.text_run = Some(WindowAccessibilityTextRun {
        direction: WindowAccessibilityTextDirection::LeftToRight,
        character_lengths: vec![1, 1],
        character_positions: vec![0.0, 8.0],
        character_widths: vec![8.0, 6.0],
    });
    exchange.publish(
        PRIMARY_WINDOW_ID,
        tree(vec![
            node(1, WindowAccessibilityRole::Window),
            input.clone(),
            run.clone(),
        ]),
    );
    exchange.take_update(PRIMARY_WINDOW_ID);

    input.text_selection = Some(WindowAccessibilityTextSelection {
        anchor: WindowAccessibilityTextPosition {
            node: WindowAccessibilityNodeId(3),
            character_index: 0,
        },
        focus: WindowAccessibilityTextPosition {
            node: WindowAccessibilityNodeId(3),
            character_index: 2,
        },
    });
    exchange.publish(
        PRIMARY_WINDOW_ID,
        tree(vec![
            node(1, WindowAccessibilityRole::Window),
            input.clone(),
            run.clone(),
        ]),
    );
    let update = exchange
        .take_update(PRIMARY_WINDOW_ID)
        .expect("selection change publishes an update");
    assert_eq!(update.changed, vec![input]);
    assert!(update.removed.is_empty());
}

#[test]
fn update_is_empty_only_when_neither_changed_nor_removed_has_entries() {
    assert!(WindowAccessibilityUpdate::default().is_empty());

    let mut exchange = WindowAccessibility::default();
    let mut stated = tree(vec![
        node(1, WindowAccessibilityRole::Window),
        node(2, WindowAccessibilityRole::Button),
    ]);
    exchange.publish(PRIMARY_WINDOW_ID, stated.clone());
    let first = exchange.take_update(PRIMARY_WINDOW_ID).expect("initial publish");
    assert!(!first.is_empty());

    stated.focus = Some(WindowAccessibilityNodeId(2));
    exchange.publish(PRIMARY_WINDOW_ID, stated);
    let focus_only = exchange.take_update(PRIMARY_WINDOW_ID).expect("focus change");
    assert!(focus_only.is_empty());

    exchange.publish(PRIMARY_WINDOW_ID, tree(vec![node(1, WindowAccessibilityRole::Window)]));
    let removal = exchange.take_update(PRIMARY_WINDOW_ID).expect("node removal");
    assert!(!removal.is_empty());
}
