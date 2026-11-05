use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};

use super::*;

#[test]
fn deleting_runtime_nodes_reaches_the_game_and_clears_selection_and_lock() {
    for paused in [false, true] {
        let (mut session, game) = playing();
        let bullet = inspect_spawned(&mut session, &game, "Bullet");
        session.set_inspector_locked(true);
        if paused {
            session.pause_play_mode().unwrap();
        }
        let authored = session.snapshot().nodes;
        let history = session.undo_history_head();
        let result = session.delete_node_selection();
        assert!(result.is_success(), "{result:?}");
        assert!(
            !game
                .lock()
                .unwrap()
                .nodes
                .iter()
                .any(|node| node.id == bullet)
        );
        assert_eq!(hierarchy(&session), ["Lamp"]);
        assert!(session.snapshot().selected_node_ids.is_empty());
        assert!(!session.snapshot().inspector_locked);
        assert_eq!(session.snapshot().nodes, authored);
        assert_eq!(session.undo_history_head(), history);
        session.exit_play_mode().unwrap();
    }
}

#[test]
fn duplicating_runtime_nodes_reaches_the_game_through_hierarchy_and_host() {
    for paused in [false, true] {
        let (mut session, game) = playing();
        let bullet = inspect_spawned(&mut session, &game, "Bullet");
        if paused {
            session.pause_play_mode().unwrap();
        }
        let authored = session.snapshot().nodes;
        let history = session.undo_history_head();
        let original = game_node(&game, bullet);
        for entry in 0..3 {
            session.select_node(&bullet.to_string());
            let copy = if entry == 0 {
                let (result, ids) = session.duplicate_nodes(&[&bullet.to_string()]);
                assert!(result.is_success(), "{result:?}");
                assert_eq!(ids.len(), 1);
                ids[0].parse().unwrap()
            } else if entry == 1 {
                let result = session.duplicate_selected_node();
                assert!(result.is_success(), "{result:?}");
                session.snapshot().selected_node_id.parse().unwrap()
            } else {
                let request = EditorHostRequest::new("Acacia.Editor.World.WorldNodes.Duplicate")
                    .with_argument("node", bullet.to_string().into());
                let response = crate::host::EditorHost::new().dispatch(&mut session, request);
                assert!(response.is_success(), "{response:?}");
                let Some(EditorHostValue::String(id)) = response.value else {
                    panic!("duplicate must return the new node id");
                };
                id.parse().unwrap()
            };
            assert_ne!(copy, bullet);
            let mut expected = original.clone();
            expected.id = copy;
            assert_eq!(game_node(&game, copy), expected);
            assert_eq!(session.snapshot().selected_node_ids, [copy.to_string()]);
            assert_eq!(game.lock().unwrap().nodes.len(), 3 + entry);
            assert_eq!(session.snapshot().nodes, authored);
            assert_eq!(session.undo_history_head(), history);
        }
        session.exit_play_mode().unwrap();
    }
}

#[test]
fn mixed_play_selections_are_duplicated_and_deleted_in_the_running_world() {
    let (mut session, game) = playing();
    let bullet = inspect_spawned(&mut session, &game, "Bullet");
    let lamp = game.lock().unwrap().nodes[0].id;
    let authored = session.snapshot().nodes;
    let history = session.undo_history_head();
    let (result, copies) = session.duplicate_nodes(&[&lamp.to_string(), &bullet.to_string()]);
    assert!(result.is_success(), "{result:?}");
    assert_eq!(copies.len(), 2);
    assert_eq!(session.snapshot().selected_node_ids, copies);
    assert_eq!(game.lock().unwrap().nodes.len(), 4);
    assert!(session.delete_node_selection().is_success());
    assert_eq!(game.lock().unwrap().nodes.len(), 2);
    session.select_nodes(&[lamp.to_string(), bullet.to_string()]);
    assert!(session.delete_node_selection().is_success());
    assert!(game.lock().unwrap().nodes.is_empty());
    assert_eq!(session.snapshot().nodes, authored);
    assert_eq!(session.undo_history_head(), history);
    session.exit_play_mode().unwrap();
}

#[test]
fn host_runtime_hierarchy_actions_reject_invalid_targets_without_using_selection() {
    for api in ["Delete", "Duplicate"] {
        for target in ["invalid-node-id".to_string(), Uuid::new_v4().to_string()] {
            let (mut session, game) = playing();
            let bullet = inspect_spawned(&mut session, &game, "Bullet");
            let before = game.lock().unwrap().nodes.clone();
            let history = session.undo_history_head();
            let request = EditorHostRequest::new(format!("Acacia.Editor.World.WorldNodes.{api}"))
                .with_argument("node", target.into());
            let response = crate::host::EditorHost::new().dispatch(&mut session, request);
            assert!(!response.is_success(), "{api}: {response:?}");
            assert_eq!(game.lock().unwrap().nodes, before);
            assert_eq!(session.snapshot().selected_node_ids, [bullet.to_string()]);
            assert_eq!(session.undo_history_head(), history);
            session.exit_play_mode().unwrap();
        }
    }
}
