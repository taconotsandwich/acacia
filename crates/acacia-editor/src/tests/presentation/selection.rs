use crate::presentation::selection::*;
use crate::session::EditorSession;
use crate::state::{NewNodeParent, NodeDimension};
use std::path::Path;

fn ids(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn active_after_selection_keeps_clicked_when_present() {
    assert_eq!(active_after_selection(&ids(&["a", "b"]), "a"), "a");
}

#[test]
fn active_after_selection_promotes_survivor_when_clicked_removed() {
    // Ctrl-removing the active node promotes a remaining member so the
    // highlight set stays live.
    assert_eq!(active_after_selection(&ids(&["b", "c"]), "a"), "c");
}

#[test]
fn active_after_selection_falls_back_to_clicked_when_set_emptied() {
    assert_eq!(active_after_selection(&[], "a"), "a");
}

#[test]
fn compute_selection_plain_click_selects_single() {
    let visible = ids(&["a", "b", "c"]);
    let current = ids(&["a", "b"]);
    assert_eq!(
        compute_selection("c", false, false, "a", &current, &visible),
        ids(&["c"])
    );
}

#[test]
fn compute_selection_ctrl_click_toggles_membership() {
    let visible = ids(&["a", "b", "c"]);
    // Add when absent.
    assert_eq!(
        compute_selection("c", true, false, "a", &ids(&["a"]), &visible),
        ids(&["a", "c"])
    );
    // Remove when present.
    assert_eq!(
        compute_selection("a", true, false, "a", &ids(&["a", "c"]), &visible),
        ids(&["c"])
    );
}

#[test]
fn compute_selection_shift_click_selects_inclusive_range() {
    let visible = ids(&["a", "b", "c", "d"]);
    // Anchor before the clicked row.
    assert_eq!(
        compute_selection("c", false, true, "a", &[], &visible),
        ids(&["a", "b", "c"])
    );
    // Anchor after the clicked row (order-independent).
    assert_eq!(
        compute_selection("a", false, true, "c", &[], &visible),
        ids(&["a", "b", "c"])
    );
}

#[test]
fn compute_selection_shift_without_anchor_falls_back_to_single() {
    let visible = ids(&["a", "b", "c"]);
    assert_eq!(
        compute_selection("b", false, true, "", &[], &visible),
        ids(&["b"])
    );
}

#[test]
fn viewport_toggle_additive_adds_picked_when_absent() {
    let current = ids(&["a"]);
    assert_eq!(
        viewport_selection_toggle(Some("b"), &current, true),
        ids(&["a", "b"])
    );
}

#[test]
fn viewport_toggle_additive_removes_picked_when_present() {
    let current = ids(&["a", "b"]);
    assert_eq!(
        viewport_selection_toggle(Some("a"), &current, true),
        ids(&["b"])
    );
}

#[test]
fn viewport_toggle_plain_click_replaces_with_picked() {
    let current = ids(&["a", "b"]);
    assert_eq!(
        viewport_selection_toggle(Some("c"), &current, false),
        ids(&["c"])
    );
}

#[test]
fn viewport_toggle_additive_empty_space_preserves_selection() {
    let current = ids(&["a", "b"]);
    assert_eq!(
        viewport_selection_toggle(None, &current, true),
        ids(&["a", "b"])
    );
}

#[test]
fn viewport_toggle_plain_empty_space_preserves_selection() {
    // The handler short-circuits a plain empty-space click before calling the
    // helper, but the pure function still leaves the set untouched so it can
    // never clear on its own.
    let current = ids(&["a", "b"]);
    assert_eq!(
        viewport_selection_toggle(None, &current, false),
        ids(&["a", "b"])
    );
}

/// Create three top-level world nodes in a fresh project, returning their ids.
/// Mirrors what the hierarchy/viewport tests need: a real session whose snapshot
/// carries the session-authoritative multi-selection set.
fn session_with_three_top_level_nodes(
    project_dir: &Path,
) -> (EditorSession, String, String, String) {
    let (mut session, _info) =
        EditorSession::create_project(project_dir, None).expect("create project");
    session.new_world(None);
    let make = |session: &mut EditorSession| {
        session
            .create_node_with_options(None, NewNodeParent::TopLevel, None, NodeDimension::D3)
            .1
            .expect("created node id")
    };
    let a = make(&mut session);
    let b = make(&mut session);
    let c = make(&mut session);
    (session, a, b, c)
}

/// The world-hierarchy `on_select_node_at` handler feeds an ordered, active-first
/// id list to `EditorSession::select_nodes` (the clicked row first, the rest of
/// the multi-selection after). This walks the exact composition the handler runs
/// -- `compute_selection` grows the snapshot's session-authoritative set, then
/// `active_after_selection` picks the active node and the list is rebuilt
/// active-first -- against a real session, asserting the snapshot the sinks
/// render: the clicked node is active and the full set is tracked in order.
#[test]
fn hierarchy_multi_select_orders_session_selected_ids_active_first() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (mut session, a, b, c) =
        session_with_three_top_level_nodes(&temp.path().join("multi-select-project"));

    // Seed a two-node multi-selection (a active). The snapshot is the base the
    // handler reads -- there is no bridge-side selection store any more.
    session.select_nodes(&[a.clone(), b.clone()]);
    let base = session.snapshot().selected_node_ids;
    assert_eq!(base, vec![a.clone(), b.clone()]);

    // Ctrl-click c: the handler grows the set, then reorders active-first before
    // calling select_nodes. `visible` is unused for a ctrl (non-range) click.
    session.select_hierarchy_row(&c, true, false);

    let snapshot = session.snapshot();
    // The clicked row is active and drives the inspector...
    assert_eq!(snapshot.selected_node_id, c);
    // ...and the whole set is tracked, active-first, exactly as passed.
    assert_eq!(
        snapshot.selected_node_ids,
        vec![c.clone(), a.clone(), b.clone()]
    );
    assert_eq!(snapshot.inspector_selection_count, 3);
}

/// A plain (non-modifier) pick of a row that is already part of a multi-selection
/// -- the viewport's plain click-pick, and the hierarchy row's plain
/// `select-node` -- collapses the selection to just that node. Because the set is
/// session-authoritative, the collapse shows through the snapshot the sinks
/// render; previously a bridge-side set lingered, leaving a phantom multi-row
/// highlight and wrongly enabling the single-selection-only Rename / Save as Node
/// Asset gates.
#[test]
fn plain_select_of_multi_selection_member_collapses_snapshot_selection() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (mut session, a, b, c) =
        session_with_three_top_level_nodes(&temp.path().join("collapse-project"));

    session.select_nodes(&[a.clone(), b.clone(), c.clone()]);
    let snapshot = session.snapshot();
    assert_eq!(
        snapshot.selected_node_ids,
        vec![a.clone(), b.clone(), c.clone()]
    );
    assert_eq!(snapshot.inspector_selection_count, 3);

    // Plain-pick member b (what the shell now issues for a viewport plain click):
    // the set collapses to just b.
    session.select_node(&b);
    let snapshot = session.snapshot();
    assert_eq!(snapshot.selected_node_id, b);
    assert_eq!(snapshot.selected_node_ids, vec![b.clone()]);
    // Rename / Save as Node Asset gate on this being 1 again.
    assert_eq!(snapshot.inspector_selection_count, 1);
}

/// `on_select_node_for_context` preserves a multi-selection when the clicked row
/// is already a member: the set is kept (as a set) and only the active node moves
/// onto the clicked row. This is the Unity-parity rule that keeps count>1 -- so
/// Rename / Save as Node Asset stay disabled and Duplicate/Delete keep acting on
/// the whole set -- while single-target menu actions point at the clicked row.
#[test]
fn context_click_on_selected_member_preserves_set_and_moves_active() {
    use std::collections::HashSet;

    let temp = tempfile::tempdir().expect("tempdir");
    let (mut session, a, b, c) =
        session_with_three_top_level_nodes(&temp.path().join("context-preserve-project"));

    session.select_nodes(&[a.clone(), b.clone(), c.clone()]);

    // The precise sequence on_select_node_for_context runs when the clicked id
    // (b) is a member of the current selection: rebuild the set clicked-first and
    // re-select.
    session.select_node_for_context(&b);

    let snapshot = session.snapshot();
    // The active node moved onto the clicked row (single-target menu actions and
    // the inspector follow the active id)...
    assert_eq!(snapshot.selected_node_id, b);
    assert_eq!(snapshot.selected_node_ids.first(), Some(&b));
    // ...but the full selection is preserved as a set: count stays 3, so Rename /
    // Save as Node Asset stay disabled and Duplicate/Delete act on all three.
    assert_eq!(
        snapshot
            .selected_node_ids
            .iter()
            .cloned()
            .collect::<HashSet<_>>(),
        HashSet::from([a, b.clone(), c])
    );
    assert_eq!(snapshot.inspector_selection_count, 3);
}

/// `on_select_node_for_context` replaces the selection when the clicked row is
/// NOT part of it -- exactly today's plain-select behavior -- so right-clicking
/// outside the current selection targets just that row.
#[test]
fn context_click_outside_selection_replaces_with_clicked_row() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (mut session, a, b, c) =
        session_with_three_top_level_nodes(&temp.path().join("context-replace-project"));

    session.select_nodes(&[a.clone(), b.clone()]);

    // The clicked id (c) is not a member, so the handler falls to the plain
    // replace branch (`session.select_node`).
    session.select_node_for_context(&c);

    let snapshot = session.snapshot();
    assert_eq!(snapshot.selected_node_id, c);
    assert_eq!(snapshot.selected_node_ids, vec![c]);
    assert_eq!(snapshot.inspector_selection_count, 1);
}

#[test]
fn reparent_mark_status_uses_node_name_when_present() {
    assert_eq!(reparent_mark_status("Camera"), "Marked: Camera");
}

#[test]
fn reparent_mark_status_falls_back_for_unnamed_node() {
    assert_eq!(reparent_mark_status(""), "Marked: (unnamed node)");
}

#[test]
fn marked_reparent_uses_session_identity_and_clears_after_attempt_and_world_change() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, a, b, _) =
        session_with_three_top_level_nodes(&temp.path().join("reparent-gesture"));
    session.select_node(&a);
    assert!(session.mark_reparent_source().is_success());
    session.select_node(&b);
    assert!(session.move_marked_node_into_selected().is_success());
    assert!(session.presentation().reparent_marked_node.is_empty());
    assert_eq!(
        session
            .snapshot()
            .nodes
            .iter()
            .find(|n| n.id == a)
            .unwrap()
            .parent_id
            .as_deref(),
        Some(b.as_str())
    );
    session.select_node(&b);
    session.mark_reparent_source();
    session.select_node(&a);
    assert!(!session.move_marked_node_into_selected().is_success());
    assert!(session.presentation().reparent_marked_node.is_empty());
    session.mark_reparent_source();
    session.new_world(None);
    assert!(session.presentation().reparent_marked_node.is_empty());
}

#[test]
fn hierarchy_range_uses_filtered_rows_and_viewport_empty_click_policy() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, a, b, c) =
        session_with_three_top_level_nodes(&temp.path().join("selection-gestures"));
    session.rename_node(&a, "Match A");
    session.rename_node(&b, "Hidden B");
    session.rename_node(&c, "Match C");
    session.presentation_mut().hierarchy.filter = "Match".into();
    session.select_hierarchy_row(&a, false, false);
    session.select_hierarchy_row(&c, false, true);
    assert_eq!(
        session.snapshot().selected_node_ids,
        vec![c.clone(), a.clone()]
    );
    session.select_viewport_pick(None, true);
    assert_eq!(session.snapshot().selected_node_ids, vec![c, a]);
    session.select_viewport_pick(None, false);
    assert!(session.snapshot().selected_node_ids.is_empty());
}

/// A cart whose `Game.Cart` script marks it as a selection base, with a body
/// and a wheel under it, and an unrelated crate.
fn session_with_a_selection_base() -> EditorSession {
    let mut state = crate::state::EditorState::default();
    let mut cart = crate::state::ScriptBehaviorEntry::managed(
        "Game.Cart",
        "Cart",
        1,
        0,
        crate::state::ScriptDimension::General,
    )
    .unwrap();
    cart.descriptor.selection_base = true;
    let plain = crate::state::ScriptBehaviorEntry::managed(
        "Game.Plain",
        "Plain",
        2,
        0,
        crate::state::ScriptDimension::General,
    )
    .unwrap();
    state.set_script_behavior_manifest(vec![cart, plain], None);
    let node = |id: &str, parent: Option<&str>, script: &str| {
        let mut node = crate::state::Node::new(id, id);
        node.parent_id = parent.map(str::to_owned);
        node.scripts.insert(
            script.to_owned(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
        node
    };
    state.set_nodes(vec![
        node("cart", None, "Game.Cart"),
        node("body", Some("cart"), "Game.Plain"),
        node("wheel", Some("body"), "Game.Plain"),
        node("crate", None, "Game.Plain"),
    ]);
    EditorSession::from_state(state)
}

#[test]
fn pick_selects_selection_base_then_the_child_on_a_second_click() {
    let mut session = session_with_a_selection_base();
    let selected = |session: &EditorSession| session.snapshot().selected_node_ids;

    session.select_viewport_pick(Some("wheel"), false);
    assert_eq!(selected(&session), ids(&["cart"]), "the nearest base first");
    session.select_viewport_pick(Some("wheel"), false);
    assert_eq!(
        selected(&session),
        ids(&["wheel"]),
        "then the clicked child"
    );
    session.select_viewport_pick(Some("wheel"), false);
    assert_eq!(selected(&session), ids(&["wheel"]), "and the child stays");

    // With the body selected, between the base and the wheel, a click on the
    // wheel reaches the wheel.
    session.select_node("body");
    session.select_viewport_pick(Some("wheel"), false);
    assert_eq!(selected(&session), ids(&["wheel"]));

    // Away from the object, the next click on it starts at the base again.
    session.select_viewport_pick(Some("crate"), false);
    assert_eq!(
        selected(&session),
        ids(&["crate"]),
        "no base above the crate"
    );
    session.select_viewport_pick(Some("wheel"), false);
    assert_eq!(selected(&session), ids(&["cart"]));
    session.select_viewport_pick(Some("cart"), false);
    assert_eq!(selected(&session), ids(&["cart"]), "a base picks itself");

    // An additive click resolves the same way.
    session.select_viewport_pick(Some("crate"), false);
    session.select_viewport_pick(Some("body"), true);
    assert_eq!(selected(&session), ids(&["cart", "crate"]));
    session.select_viewport_pick(Some("body"), true);
    assert_eq!(selected(&session), ids(&["body", "cart", "crate"]));
}
