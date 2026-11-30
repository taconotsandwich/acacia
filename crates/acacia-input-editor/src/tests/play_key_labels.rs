use super::*;
use acacia_editor::play::PlayInput;
use acacia_editor::test_play_backend::{Backend, session};
use acacia_editor_host::session_thread::SessionThread;
use acacia_input::injection::{InputQueue, PendingInput};

#[test]
fn editor_labels_reach_play_start_layout_changes_and_restart() {
    crate::initialize_editor_registry();
    let backend = Backend::default();
    let inputs = backend.inputs();
    let thread = SessionThread::spawn(move || session(backend)).unwrap();
    let handle = thread.handle();
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_input::InputPlugin);
    let queue = InputQueue::install(app.world.resource_mut::<InputResource>());
    PendingInput::default().apply_to(&app.world.resource::<InputResource>(), &queue);
    queue.set_key_labels(vec![("KeyW".into(), "Z".into())]);
    app.add_resource(handle.clone());
    install(&mut app);
    app.add_exclusive_system(Phase::Update, |world| {
        world
            .resource::<SessionHandle>()
            .with_session(|session| {
                if session.play_session_state().can_enter() {
                    session.enter_play_mode().unwrap();
                }
            })
            .unwrap();
    });
    let labels = || {
        inputs
            .lock()
            .unwrap()
            .iter()
            .filter_map(|message| {
                if let PlayInput::KeyLabels(labels) = message {
                    Some(labels.clone())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    app.update();
    assert_eq!(labels().len(), 1);
    assert!(labels()[0].contains(&("KeyW".into(), "Z".into())));
    app.update();
    assert_eq!(labels().len(), 1, "unchanged layouts are not resent");
    handle
        .with_session(|session| session.pause_play_mode().unwrap())
        .unwrap();
    queue.set_key_labels(vec![("KeyQ".into(), "A".into())]);
    app.update();
    assert_eq!(labels().len(), 2);
    assert!(labels()[1].contains(&("KeyW".into(), "W".into())));
    assert!(labels()[1].contains(&("KeyQ".into(), "A".into())));
    handle
        .with_session(|session| {
            session.exit_play_mode().unwrap();
            session.enter_play_mode().unwrap();
        })
        .unwrap();
    assert_eq!(
        labels().len(),
        3,
        "a new child receives the unchanged layout"
    );
    assert_eq!(labels()[1], labels()[2]);
    handle
        .with_session(|session| session.reload_active_play_scripts().unwrap())
        .unwrap();
    assert_eq!(
        labels().len(),
        4,
        "script reload resends the current layout"
    );
    assert_eq!(labels()[2], labels()[3]);
    assert!(
        handle
            .with_session(
                |session| session.set_play_key_labels(vec![("UnknownKey".into(), "?".into())])
            )
            .unwrap()
            .is_err()
    );
    assert_eq!(
        labels().len(),
        4,
        "invalid metadata leaves the installed table intact"
    );
    handle
        .with_session(|session| session.exit_play_mode().unwrap())
        .unwrap();
    thread.stop().unwrap();
}
