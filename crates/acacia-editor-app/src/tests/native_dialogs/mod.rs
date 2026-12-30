use super::*;
use acacia_editor::state::ConsoleLevel;

#[test]
fn unsaved_changes_dialogs_use_custom_three_choice_buttons_and_cancel_on_dismissal() {
    use rfd::MessageDialogResult;

    assert_eq!(
        format!("{:?}", three_choice_buttons(WORLD_SAVE_BUTTONS)),
        r#"YesNoCancelCustom("Save", "Don't Save", "Cancel")"#
    );
    assert_eq!(
        format!("{:?}", three_choice_buttons(PREVIEW_SAVE_BUTTONS)),
        r#"YesNoCancelCustom("Apply", "Discard", "Cancel")"#
    );

    for (response, expected) in [
        (MessageDialogResult::Custom("Save".into()), SaveDecision::Save),
        (MessageDialogResult::Custom("Don't Save".into()), SaveDecision::Discard),
        (MessageDialogResult::Custom("Cancel".into()), SaveDecision::Cancel),
        (MessageDialogResult::Cancel, SaveDecision::Cancel),
        (MessageDialogResult::Yes, SaveDecision::Cancel),
        (MessageDialogResult::No, SaveDecision::Cancel),
        (MessageDialogResult::Ok, SaveDecision::Cancel),
        (MessageDialogResult::Custom("Apply".into()), SaveDecision::Cancel),
    ] {
        assert_eq!(three_choice_decision(WORLD_SAVE_BUTTONS, response), expected);
    }

    for (response, expected) in [
        (MessageDialogResult::Custom("Apply".into()), SaveDecision::Save),
        (MessageDialogResult::Custom("Discard".into()), SaveDecision::Discard),
        (MessageDialogResult::Custom("Cancel".into()), SaveDecision::Cancel),
        (MessageDialogResult::Cancel, SaveDecision::Cancel),
        (MessageDialogResult::Yes, SaveDecision::Cancel),
        (MessageDialogResult::No, SaveDecision::Cancel),
        (MessageDialogResult::Ok, SaveDecision::Cancel),
        (MessageDialogResult::Custom("Save".into()), SaveDecision::Cancel),
    ] {
        assert_eq!(three_choice_decision(PREVIEW_SAVE_BUTTONS, response), expected);
    }
}

#[test]
fn window_close_prompt_uses_save_discard_cancel_and_cancels_without_an_answer() {
    use rfd::MessageDialogResult;
    for (response, expected) in [
        (MessageDialogResult::Custom("Save".into()), SaveDecision::Save),
        (MessageDialogResult::Custom("Discard".into()), SaveDecision::Discard),
        (MessageDialogResult::Custom("Cancel".into()), SaveDecision::Cancel),
        (MessageDialogResult::Cancel, SaveDecision::Cancel),
        (MessageDialogResult::Yes, SaveDecision::Cancel),
    ] {
        assert_eq!(window_close::decision(response), expected);
    }
}

/// Revealing or opening an asset's source logs Slint's words under its
/// project path (`asset_actions/edit.rs` 51-106).
#[test]
fn asset_source_logs_name_the_project_path() {
    for (reveal, result, level, message) in [
        (
            true,
            Ok(()),
            ConsoleLevel::Info,
            "Revealed art/a.png in the file manager.",
        ),
        (
            false,
            Ok(()),
            ConsoleLevel::Info,
            "Opened art/a.png in the default app.",
        ),
        (
            true,
            Err("no handler"),
            ConsoleLevel::Error,
            "Failed to reveal art/a.png: no handler",
        ),
        (
            false,
            Err("no handler"),
            ConsoleLevel::Error,
            "Failed to open art/a.png: no handler",
        ),
    ] {
        let entry = asset_source_entry("art/a.png", reveal, result);
        assert_eq!(
            (
                entry.level,
                entry.message.as_str(),
                entry.source.as_str(),
                entry.instance.as_deref(),
            ),
            (level, message, "assets", None),
        );
    }
}

/// A page the browser does not open, such as a component's help page, is
/// logged as an error naming the page.
#[test]
fn a_page_the_browser_does_not_open_is_logged() {
    let entry = open_url_error("https://docs.example.com/health", "no browser");
    assert_eq!(
        (
            entry.level,
            entry.message.as_str(),
            entry.source.as_str(),
            entry.instance.as_deref(),
        ),
        (
            ConsoleLevel::Error,
            "Failed to open https://docs.example.com/health: no browser",
            "editor",
            None,
        ),
    );
}

/// The rebuild prompt answers with the label of the button pressed, on
/// NSAlert and on zenity alike; anything else is a prompt that failed to open
/// or closed without an answer.
#[test]
fn the_rebuild_prompt_decides_by_the_button_pressed() {
    use acacia_editor_host::play_presentation::RebuildDecision;
    use rfd::MessageDialogResult;
    let decided = |response| match rebuild::decision(response) {
        Some(RebuildDecision::Build) => "build",
        Some(RebuildDecision::PlayAnyway) => "play anyway",
        Some(RebuildDecision::Cancel) => "cancel",
        None => "no answer",
    };
    for (response, decision) in [
        (MessageDialogResult::Custom("Rebuild and Play".into()), "build"),
        (MessageDialogResult::Custom("Play Anyway".into()), "play anyway"),
        (MessageDialogResult::Custom("Cancel".into()), "cancel"),
        (MessageDialogResult::Cancel, "no answer"),
        (MessageDialogResult::Yes, "no answer"),
    ] {
        assert_eq!(decided(response.clone()), decision, "{response:?}");
    }
}

/// Without an answer Play is not entered, and the window says so; a pressed
/// Cancel needs no word.
#[test]
fn a_rebuild_prompt_without_an_answer_tells_that_play_is_canceled() {
    use acacia_editor_host::{notifications::NotificationKind, play_presentation::RebuildDecision};
    let (mut world, thread) = dialog_world(false, None);
    world.insert_resource(acacia_editor_ui::surfaces::EditorSurfaces::default());
    let session = world.resource::<SessionHandle>().clone();

    rebuild::decide(&mut world, &session, Some(RebuildDecision::Cancel));
    assert!(world.resource::<EditorPlatform>().notifications.is_empty());

    rebuild::decide(&mut world, &session, None);
    let notices = &world.resource::<EditorPlatform>().notifications;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, NotificationKind::Error);
    assert_eq!(notices[0].message, rebuild::NO_ANSWER);
    thread.stop().unwrap();
}

/// The prompt asks Slint's question under the reason the build check gave
/// (`script_rebuild_dialog.slint` 12-60).
#[test]
fn the_rebuild_prompt_asks_under_its_reason() {
    assert_eq!(
        rebuild::description("A Rust script changed."),
        "A Rust script changed.\n\nRebuild before entering Play?"
    );
}

fn dialog_world(
    dirty: bool,
    saveable_root: Option<&std::path::Path>,
) -> (World, acacia_editor_host::session_thread::SessionThread) {
    use acacia_editor::dock::controller::DockState;
    use acacia_editor::session::EditorSession;
    use acacia_editor::state::EditorState;
    use acacia_editor_host::editor_services::EditorServiceInputs;
    use acacia_editor_host::session_thread::SessionThread;
    use std::cell::RefCell;
    use std::rc::Rc;

    crate::initialize_editor_registry();
    let root = saveable_root.map(std::path::Path::to_path_buf);
    let thread = SessionThread::spawn_services(move || {
        let mut state = EditorState::default();
        if let Some(root) = root {
            std::fs::create_dir_all(root.join("assets/worlds")).unwrap();
            state.set_project("test", root.display().to_string(), "");
            state.new_world("assets/worlds/main.acacia");
        } else if dirty {
            state.new_world("assets/worlds/main.acacia");
        }
        let mut session = EditorSession::from_state(state);
        if dirty {
            session.create_node();
        }
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(session)),
            managed_editor: Default::default(),
            dock: DockState::new(),
            world_views: None,
            logs,
        })
        .map_err(Into::into)
    })
    .unwrap();
    let mut world = World::new();
    world.insert_resource(thread.handle());
    world.insert_resource(FrameDemand::default());
    world.insert_resource(EditorPlatform::default());
    world.insert_resource(NativeDialogs::default());
    world.insert_resource(ReturnToLauncher::default());
    world.insert_resource(WindowCloseRequests::default());
    world.insert_resource(WindowCommands::default());
    (world, thread)
}

#[test]
fn cancel_on_the_save_prompt_starts_no_launcher() {
    let (mut world, thread) = dialog_world(true, None);
    let session = world.resource::<SessionHandle>().clone();
    let mut launches = 0usize;

    world
        .resource_mut::<EditorPlatform>()
        .requests
        .push(PlatformRequest::ReturnToLauncher);
    update_with(&mut world, || launches += 1);
    assert_eq!(launches, 0);
    assert!(world.resource::<EditorPlatform>().dialog_open);
    assert!(world.resource::<WindowCommands>().queue.is_empty());
    assert!(matches!(
        world
            .resource_mut::<NativeDialogs>()
            .get_mut()
            .as_ref()
            .map(|dialog| &dialog.kind),
        Some(DialogKind::SaveChanges)
    ));

    let pending = answer_save_changes(&mut world, &session, SaveDecision::Cancel, || launches += 1);
    assert!(pending.is_none());
    assert_eq!(launches, 0);
    assert!(!world.resource::<ReturnToLauncher>().0);
    assert!(world.resource::<WindowCommands>().queue.is_empty());

    // A later plain Quit must not inherit the cancelled return-to-launcher intent.
    world.resource_mut::<NativeDialogs>().set(None);
    world
        .resource_mut::<EditorPlatform>()
        .requests
        .push(PlatformRequest::Document(DocumentIntent::Quit));
    update_with(&mut world, || launches += 1);
    assert_eq!(launches, 0);
    assert!(matches!(
        world
            .resource_mut::<NativeDialogs>()
            .get_mut()
            .as_ref()
            .map(|dialog| &dialog.kind),
        Some(DialogKind::SaveChanges)
    ));
    let _ = answer_save_changes(&mut world, &session, SaveDecision::Discard, || launches += 1);
    assert_eq!(launches, 0);
    assert!(
        world
            .resource::<WindowCommands>()
            .queue
            .contains(&acacia_window::WindowCommand::RequestClose { id: PRIMARY_WINDOW_ID })
    );

    thread.stop().unwrap();
}

#[test]
fn return_to_launcher_starts_launcher_only_after_save_or_discard_or_clean_quit() {
    // Discard after SaveChanges prompt.
    let (mut world, thread) = dialog_world(true, None);
    let session = world.resource::<SessionHandle>().clone();
    let mut launches = 0usize;
    world
        .resource_mut::<EditorPlatform>()
        .requests
        .push(PlatformRequest::ReturnToLauncher);
    update_with(&mut world, || launches += 1);
    assert_eq!(launches, 0);
    let pending = answer_save_changes(&mut world, &session, SaveDecision::Discard, || launches += 1);
    assert!(pending.is_none());
    assert_eq!(launches, 1);
    assert!(
        world
            .resource::<WindowCommands>()
            .queue
            .contains(&acacia_window::WindowCommand::RequestClose { id: PRIMARY_WINDOW_ID })
    );
    thread.stop().unwrap();

    // Save after SaveChanges prompt.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("save-project");
    let (mut world, thread) = dialog_world(true, Some(&project_dir));
    let session = world.resource::<SessionHandle>().clone();
    let mut launches = 0usize;
    world
        .resource_mut::<EditorPlatform>()
        .requests
        .push(PlatformRequest::ReturnToLauncher);
    update_with(&mut world, || launches += 1);
    assert_eq!(launches, 0);
    let pending = answer_save_changes(&mut world, &session, SaveDecision::Save, || launches += 1);
    assert!(pending.is_none());
    assert_eq!(launches, 1);
    assert!(
        world
            .resource::<WindowCommands>()
            .queue
            .contains(&acacia_window::WindowCommand::RequestClose { id: PRIMARY_WINDOW_ID })
    );
    thread.stop().unwrap();

    // Clean quit starts immediately.
    let (mut world, thread) = dialog_world(false, None);
    let mut launches = 0usize;
    world
        .resource_mut::<EditorPlatform>()
        .requests
        .push(PlatformRequest::ReturnToLauncher);
    update_with(&mut world, || launches += 1);
    assert_eq!(launches, 1);
    assert!(
        world
            .resource::<WindowCommands>()
            .queue
            .contains(&acacia_window::WindowCommand::RequestClose { id: PRIMARY_WINDOW_ID })
    );
    thread.stop().unwrap();
}

#[cfg(unix)]
#[test]
fn return_to_launcher_focuses_running_launcher_without_spawning() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let temp = tempfile::tempdir().unwrap();
    let socket = temp.path().join(acacia_editor_protocol::launcher::LAUNCHER_SOCKET_FILE);

    let mut spawns = 0usize;
    assert!(try_spawn_or_focus_launcher(&socket, || spawns += 1));
    assert_eq!(spawns, 1);

    let focused = Arc::new(AtomicUsize::new(0));
    let _guard = acacia_editor_protocol::control::spawn(socket.clone(), {
        let focused = Arc::clone(&focused);
        move |line, _| {
            assert!(line.contains("Acacia.Launcher.Focus"), "{line}");
            focused.fetch_add(1, Ordering::Relaxed);
            acacia_editor_protocol::encode_response_or_fallback(&acacia_editor_protocol::EditorHostResponse::success(
                Some(acacia_editor_protocol::EditorHostValue::Object(
                    [(
                        "status".to_owned(),
                        acacia_editor_protocol::EditorHostValue::String("succeeded".to_owned()),
                    )]
                    .into(),
                )),
            ))
        }
    })
    .unwrap();

    assert!(!try_spawn_or_focus_launcher(&socket, || spawns += 1));
    assert_eq!(spawns, 1);
    assert_eq!(focused.load(Ordering::Relaxed), 1);
}
