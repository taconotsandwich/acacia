use acacia_editor::play::PlayInput;
use acacia_editor::test_play_backend::{Backend, session};
use acacia_editor_host::live_routes::{game_view_send_input, game_view_send_text};

#[test]
fn game_view_send_input_rejects_unknown_keys_before_sending_to_the_game() {
    crate::initialize_editor_registry();
    let backend = Backend::default();
    let inputs = backend.inputs();
    let mut session = session(backend);
    session.enter_play_mode().unwrap();

    let response = game_view_send_input(&mut session, &["KeyA".into(), "A".into()]);
    assert!(!response.is_success(), "{response:?}");
    assert!(
        response
            .error
            .unwrap()
            .message
            .contains("unknown keyboard control 'A'")
    );
    assert!(inputs.lock().unwrap().is_empty());

    assert!(game_view_send_input(&mut session, &["KeyA".into()]).is_success());
    assert!(game_view_send_input(&mut session, &[]).is_success());
    assert!(game_view_send_text(&mut session, "hello").is_success());
    session.send_play_pointer(1.0, 2.0, &[]).unwrap();
    assert_eq!(
        *inputs.lock().unwrap(),
        [
            PlayInput::Keys(vec!["KeyA".into()]),
            PlayInput::Keys(vec![]),
            PlayInput::Text("hello".into()),
            PlayInput::Pointer {
                x: 1.0,
                y: 2.0,
                buttons: vec![]
            },
        ]
    );
    session.exit_play_mode().unwrap();
}
