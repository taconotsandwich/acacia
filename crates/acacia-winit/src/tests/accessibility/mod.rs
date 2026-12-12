use super::*;

use acacia_window::WindowAccessibilityActions;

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

fn update(nodes: Vec<WindowAccessibilityNode>) -> WindowAccessibilityUpdate {
    WindowAccessibilityUpdate {
        root: nodes.first().map(|node| node.id),
        focus: None,
        changed: nodes,
        removed: Vec::new(),
    }
}

fn request(action: Action, data: Option<ActionData>) -> ActionRequest {
    ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: NodeId(7),
        data,
    }
}

#[test]
fn what_a_window_states_is_what_the_platform_is_sent() {
    let mut window = node(1, WindowAccessibilityRole::Window);
    window.children = vec![WindowAccessibilityNodeId(2)];
    let mut button = node(2, WindowAccessibilityRole::Button);
    button.name = Some("Play".to_owned());
    button.description = Some("Start the run".to_owned());
    button.bounds = [10.0, 20.0, 30.0, 40.0];

    let sent = tree_update(&update(vec![window, button])).expect("a stated window has a root");
    assert_eq!(sent.tree.expect("a tree names its root").root, NodeId(1));
    assert_eq!(sent.nodes.len(), 2);

    let (id, root) = &sent.nodes[0];
    assert_eq!(*id, NodeId(1));
    assert_eq!(root.role(), Role::Window);
    assert_eq!(root.children(), [NodeId(2)]);

    let (_, button) = &sent.nodes[1];
    assert_eq!(button.role(), Role::Button);
    assert_eq!(button.label(), Some("Play"));
    assert_eq!(button.description(), Some("Start the run"));
    assert_eq!(
        button.bounds(),
        Some(Rect {
            x0: 10.0,
            y0: 20.0,
            x1: 40.0,
            y1: 60.0,
        }),
        "a box is stated as a corner and a size, and read as two corners"
    );
}

#[test]
fn a_platform_tree_always_names_a_focused_node() {
    let stated = update(vec![
        node(1, WindowAccessibilityRole::Window),
        node(2, WindowAccessibilityRole::TextInput),
    ]);
    assert_eq!(
        tree_update(&stated).expect("a stated window has a root").focus,
        NodeId(1),
        "focus nowhere in particular is the window itself"
    );

    let mut focused = stated;
    focused.focus = Some(WindowAccessibilityNodeId(2));
    assert_eq!(
        tree_update(&focused).expect("a stated window has a root").focus,
        NodeId(2)
    );
}

#[test]
fn tree_depth_and_expansion_reach_the_platform_reader() {
    let mut tree = node(1, WindowAccessibilityRole::Tree);
    tree.children = vec![WindowAccessibilityNodeId(2)];
    let mut row = node(2, WindowAccessibilityRole::TreeItem);
    row.level = Some(3);
    row.expanded = Some(false);
    let sent = tree_update(&update(vec![tree, row])).unwrap();
    assert_eq!(sent.nodes[0].1.role(), Role::Tree);
    assert_eq!(sent.nodes[1].1.role(), Role::TreeItem);
    assert_eq!(sent.nodes[1].1.level(), Some(3));
    assert_eq!(sent.nodes[1].1.is_expanded(), Some(false));
}

#[test]
fn table_indices_and_sort_direction_reach_the_platform_reader() {
    let mut table = node(1, WindowAccessibilityRole::Table);
    table.table = Some(acacia_window::WindowAccessibilityTableInfo {
        row_count: Some(1001),
        column_count: Some(2),
        ..Default::default()
    });
    let mut cell = node(2, WindowAccessibilityRole::Cell);
    cell.table = Some(acacia_window::WindowAccessibilityTableInfo {
        row_index: Some(101),
        column_index: Some(1),
        row_span: Some(2),
        column_span: Some(3),
        ..Default::default()
    });
    let mut header = node(3, WindowAccessibilityRole::ColumnHeader);
    header.table = Some(acacia_window::WindowAccessibilityTableInfo {
        sort_ascending: Some(false),
        ..Default::default()
    });
    let row_header = node(4, WindowAccessibilityRole::RowHeader);
    let sent = tree_update(&update(vec![table, cell, header, row_header])).unwrap();
    assert_eq!(sent.nodes[0].1.role(), Role::Table);
    assert_eq!(sent.nodes[0].1.row_count(), Some(1001));
    assert_eq!(sent.nodes[0].1.column_count(), Some(2));
    assert_eq!(sent.nodes[1].1.row_index(), Some(101));
    assert_eq!(sent.nodes[1].1.column_index(), Some(1));
    assert_eq!(sent.nodes[1].1.row_span(), Some(2));
    assert_eq!(sent.nodes[1].1.column_span(), Some(3));
    assert_eq!(sent.nodes[2].1.role(), Role::ColumnHeader);
    assert_eq!(
        sent.nodes[2].1.sort_direction(),
        Some(accesskit::SortDirection::Descending)
    );
    assert_eq!(sent.nodes[3].1.role(), Role::RowHeader);
}

#[test]
fn a_modal_dialog_reaches_the_platform_reader_as_modal() {
    let mut modal = node(1, WindowAccessibilityRole::Dialog);
    modal.modal = true;
    modal.children = vec![WindowAccessibilityNodeId(2)];
    let open = node(2, WindowAccessibilityRole::Dialog);
    let sent = tree_update(&update(vec![modal, open])).unwrap();
    assert_eq!(sent.nodes[0].1.role(), Role::Dialog);
    assert!(sent.nodes[0].1.is_modal());
    assert_eq!(sent.nodes[1].1.role(), Role::Dialog);
    assert!(!sent.nodes[1].1.is_modal());
}

#[test]
fn a_window_that_has_stated_nothing_sends_nothing() {
    assert!(tree_update(&WindowAccessibilityUpdate::default()).is_none());
}

#[test]
fn only_what_a_node_offers_is_advertised() {
    let plain = node(1, WindowAccessibilityRole::Label);
    let sent = tree_update(&update(vec![plain])).expect("a stated window has a root");
    let (_, label) = &sent.nodes[0];
    assert!(!label.supports_action(Action::Click));
    assert!(!label.supports_action(Action::Focus));
    assert!(!label.supports_action(Action::SetValue));

    let mut input = node(1, WindowAccessibilityRole::TextInput);
    input.actions = WindowAccessibilityActions {
        focus: true,
        set_text: true,
        ..WindowAccessibilityActions::default()
    };
    input.disabled = true;
    let sent = tree_update(&update(vec![input])).expect("a stated window has a root");
    let (_, input) = &sent.nodes[0];
    assert!(input.supports_action(Action::Focus));
    assert!(input.supports_action(Action::SetValue));
    assert!(!input.supports_action(Action::Click));
    assert!(input.is_disabled());
}

#[test]
fn read_only_text_is_selectable_without_advertising_edits() {
    let mut input = node(1, WindowAccessibilityRole::TextInput);
    input.read_only = true;
    input.actions.focus = true;
    input.value = WindowAccessibilityValue::Text("node-id".into());
    let sent = platform_node(&input);
    assert!(sent.is_read_only());
    assert!(!sent.is_disabled());
    assert!(sent.supports_action(Action::Focus));
    assert!(!sent.supports_action(Action::SetValue));
    assert_eq!(sent.value(), Some("node-id"));
    input.read_only = false;
    input.actions.set_text = true;
    let sent = platform_node(&input);
    assert!(!sent.is_read_only());
    assert!(sent.supports_action(Action::SetValue));
}

#[test]
fn a_value_is_carried_as_the_kind_of_value_it_is() {
    let mut toggle = node(1, WindowAccessibilityRole::CheckBox);
    toggle.value = WindowAccessibilityValue::Toggle(true);
    let mut slider = node(2, WindowAccessibilityRole::Slider);
    slider.value = WindowAccessibilityValue::Number {
        value: 3.0,
        min: 0.0,
        max: 10.0,
    };
    let mut text = node(3, WindowAccessibilityRole::TextInput);
    text.value = WindowAccessibilityValue::Text("hello".to_owned());

    let sent = tree_update(&update(vec![toggle, slider, text])).expect("a stated window has a root");

    assert_eq!(sent.nodes[0].1.toggled(), Some(Toggled::True));
    assert_eq!(sent.nodes[1].1.numeric_value(), Some(3.0));
    assert_eq!(sent.nodes[1].1.min_numeric_value(), Some(0.0));
    assert_eq!(sent.nodes[1].1.max_numeric_value(), Some(10.0));
    assert_eq!(sent.nodes[2].1.value(), Some("hello"));
}

#[test]
fn what_the_platform_asks_becomes_what_a_window_understands() {
    assert_eq!(
        window_request(&request(Action::Focus, None)),
        Some((WindowAccessibilityNodeId(7), WindowAccessibilityRequest::Focus))
    );
    assert_eq!(
        window_request(&request(Action::Click, None)),
        Some((WindowAccessibilityNodeId(7), WindowAccessibilityRequest::Invoke))
    );
    assert_eq!(
        window_request(&request(Action::SetValue, Some(ActionData::NumericValue(4.5)))),
        Some((WindowAccessibilityNodeId(7), WindowAccessibilityRequest::SetValue(4.5)))
    );
    assert_eq!(
        window_request(&request(Action::SetValue, Some(ActionData::Value("typed".into())))),
        Some((
            WindowAccessibilityNodeId(7),
            WindowAccessibilityRequest::SetText("typed".to_owned())
        ))
    );
}

#[test]
fn an_action_nobody_offered_is_refused() {
    assert!(window_request(&request(Action::Increment, None)).is_none());
    assert!(window_request(&request(Action::SetValue, None)).is_none());
    assert!(window_request(&request(Action::ScrollUp, None)).is_none());
}

#[test]
fn a_request_meant_for_another_tree_is_not_ours() {
    let mut elsewhere = request(Action::Focus, None);
    elsewhere.target_tree = TreeId(accesskit::Uuid::from_u128(1));
    assert!(window_request(&elsewhere).is_none());
}

#[test]
fn tab_selection_and_disclosure_expansion_reach_accesskit() {
    let mut tab = node(7, WindowAccessibilityRole::Tab);
    tab.selected = true;
    assert_eq!(platform_node(&tab).role(), Role::Tab);
    assert_eq!(platform_node(&tab).is_selected(), Some(true));
    let mut disclosure = node(8, WindowAccessibilityRole::Disclosure);
    disclosure.expanded = Some(false);
    assert_eq!(platform_node(&disclosure).is_expanded(), Some(false));
}

#[test]
fn provisional_option_relationship_reaches_accesskit_without_changing_focus() {
    let mut combo = node(2, WindowAccessibilityRole::ComboBox);
    combo.active_descendant = Some(WindowAccessibilityNodeId(3));
    let mut stated = update(vec![
        node(1, WindowAccessibilityRole::Window),
        combo,
        node(3, WindowAccessibilityRole::Option),
    ]);
    stated.focus = Some(WindowAccessibilityNodeId(2));
    let sent = tree_update(&stated).unwrap();
    assert_eq!(sent.focus, NodeId(2));
    assert_eq!(sent.nodes[1].1.active_descendant(), Some(NodeId(3)));
}

#[test]
fn text_runs_and_selection_reach_accesskit() {
    let mut input = node(2, WindowAccessibilityRole::MultilineTextInput);
    input.children = vec![WindowAccessibilityNodeId(3)];
    input.value = WindowAccessibilityValue::Text("ab".into());
    input.actions = WindowAccessibilityActions {
        focus: true,
        set_text: true,
        set_text_selection: true,
        replace_selected_text: true,
        ..WindowAccessibilityActions::default()
    };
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
    let mut run = node(3, WindowAccessibilityRole::TextRun);
    run.value = WindowAccessibilityValue::Text("ab".into());
    run.bounds = [12.0, 24.0, 18.0, 16.0];
    run.text_run = Some(acacia_window::WindowAccessibilityTextRun {
        direction: WindowAccessibilityTextDirection::LeftToRight,
        character_lengths: vec![1, 1],
        character_positions: vec![0.0, 9.0],
        character_widths: vec![9.0, 9.0],
    });

    let sent = tree_update(&update(vec![node(1, WindowAccessibilityRole::Window), input, run])).unwrap();
    let (_, sent_input) = &sent.nodes[1];
    assert_eq!(sent_input.role(), Role::MultilineTextInput);
    assert!(sent_input.supports_action(Action::SetTextSelection));
    assert!(sent_input.supports_action(Action::ReplaceSelectedText));
    assert_eq!(
        sent_input.text_selection(),
        Some(&TextSelection {
            anchor: TextPosition {
                node: NodeId(3),
                character_index: 0,
            },
            focus: TextPosition {
                node: NodeId(3),
                character_index: 2,
            },
        })
    );

    let (_, sent_run) = &sent.nodes[2];
    assert_eq!(sent_run.role(), Role::TextRun);
    assert_eq!(sent_run.value(), Some("ab"));
    assert_eq!(sent_run.text_direction(), Some(TextDirection::LeftToRight));
    assert_eq!(sent_run.character_lengths(), &[1, 1]);
    assert_eq!(sent_run.character_positions(), Some(&[0.0, 9.0][..]));
    assert_eq!(sent_run.character_widths(), Some(&[9.0, 9.0][..]));
}

#[test]
fn text_selection_and_replace_selected_text_requests_translate_from_accesskit() {
    let ak_selection = TextSelection {
        anchor: TextPosition {
            node: NodeId(11),
            character_index: 1,
        },
        focus: TextPosition {
            node: NodeId(11),
            character_index: 4,
        },
    };
    assert_eq!(
        window_request(&request(
            Action::SetTextSelection,
            Some(ActionData::SetTextSelection(ak_selection)),
        )),
        Some((
            WindowAccessibilityNodeId(7),
            WindowAccessibilityRequest::SetTextSelection(WindowAccessibilityTextSelection {
                anchor: WindowAccessibilityTextPosition {
                    node: WindowAccessibilityNodeId(11),
                    character_index: 1,
                },
                focus: WindowAccessibilityTextPosition {
                    node: WindowAccessibilityNodeId(11),
                    character_index: 4,
                },
            })
        ))
    );
    assert_eq!(
        window_request(&request(
            Action::ReplaceSelectedText,
            Some(ActionData::Value("world".into())),
        )),
        Some((
            WindowAccessibilityNodeId(7),
            WindowAccessibilityRequest::ReplaceSelectedText("world".to_owned()),
        ))
    );
    assert!(window_request(&request(Action::SetTextSelection, None)).is_none());
    assert!(window_request(&request(Action::ReplaceSelectedText, None)).is_none());
    assert!(
        window_request(&request(
            Action::ReplaceSelectedText,
            Some(ActionData::NumericValue(1.0))
        ))
        .is_none()
    );
}
