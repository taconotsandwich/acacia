use acacia_editor_protocol::{EditorHostRequest, EditorHostValue, routes::route_spec};

use crate::host::EditorHost;

use super::EditorSession;
use super::play::{LifecycleBackend, LiveEdits, lamp_session};

fn playing(paused: bool) -> EditorSession {
    let mut session = lamp_session();
    let id = session.snapshot().nodes[0].id.clone();
    assert!(session.rename_node(&id, "First").is_success());
    assert!(session.rename_node(&id, "Second").is_success());
    assert!(session.undo().is_success());
    session
        .install_play_backend(LifecycleBackend::recording(&LiveEdits::default()))
        .unwrap();
    session.enter_play_mode().unwrap();
    if paused {
        session.pause_play_mode().unwrap();
    }
    let (undo, redo) = session.undo_history_head();
    assert!(undo.is_some() && redo.is_some());
    session
}

#[test]
fn play_refuses_history_replay_through_every_host_entry() {
    crate::initialize_editor_registry();
    for paused in [false, true] {
        for redo in [false, true] {
            for entry in 0..3 {
                let mut session = playing(paused);
                let before = session.snapshot().nodes;
                let head = session.undo_history_head();
                let action = if redo { "Redo" } else { "Undo" };
                if entry == 0 {
                    let result = if redo { session.redo() } else { session.undo() };
                    assert!(!result.is_success(), "{action}: {result:?}");
                } else {
                    let request =
                        EditorHostRequest::new(format!("Acacia.Editor.Undo.EditorUndo.{action}"));
                    let host = EditorHost::new();
                    let response = if entry == 1 {
                        host.dispatch(&mut session, request)
                    } else {
                        let spec = route_spec(&request.api).unwrap();
                        host.dispatch_spec_through_session(&mut session, spec, &request)
                    };
                    assert!(!response.is_success(), "{action}: {response:?}");
                }
                assert_eq!(session.snapshot().nodes, before);
                assert_eq!(session.undo_history_head(), head);
                session.exit_play_mode().unwrap();
                assert!(session.snapshot().can_undo && session.snapshot().can_redo);
            }
        }
    }
}

#[test]
fn play_history_queries_agree_with_the_edit_menu() {
    crate::initialize_editor_registry();
    for paused in [false, true] {
        let mut session = playing(paused);
        for action in ["CanUndo", "CanRedo"] {
            let request = EditorHostRequest::new(format!("Acacia.Editor.Undo.EditorUndo.{action}"));
            let host = EditorHost::new();
            let response = host.dispatch(&mut session, request.clone());
            assert_eq!(
                response.value,
                Some(EditorHostValue::Bool(false)),
                "{action}"
            );
            let spec = route_spec(&request.api).unwrap();
            let response = host.dispatch_spec_through_session(&mut session, spec, &request);
            assert_eq!(
                response.value,
                Some(EditorHostValue::Bool(false)),
                "{action}"
            );
        }
        session.exit_play_mode().unwrap();
    }
}
