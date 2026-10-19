//! The cursor the game asks its window for, as Play reports it to the editor.

use acacia_editor_play::{PlayCursor, PlayCursorIcon, PlayCursorLock, PlayInput};
use acacia_runtime::{ManagedPlayScriptReloadMode, ManagedPlayScriptReloadReport};
use acacia_window::{WindowCommands, WindowCursorIcon, WindowState};

use super::*;

#[test]
fn the_cursor_is_the_one_the_game_asks_its_window_for() {
    let mut backend = RuntimePlayBackend::new();
    assert_eq!(
        backend.cursor(),
        PlayCursor::default(),
        "no game asks for a cursor"
    );
    backend.enter(&two_root_world(), Path::new(".")).unwrap();
    assert_eq!(
        backend.cursor(),
        PlayCursor::default(),
        "a game that asked for nothing has the free cursor"
    );

    {
        let world = &mut backend.session.as_mut().unwrap().app.world;
        let commands = world.resource_mut::<WindowCommands>();
        commands.set_cursor_grab(acacia_app::CursorLockMode::Locked);
        commands.set_cursor_visible(false);
    }
    backend.step(1).unwrap();

    assert_eq!(
        backend.cursor(),
        PlayCursor {
            visible: false,
            lock: PlayCursorLock::Locked,
            ..PlayCursor::FREE
        }
    );
    backend.exit().unwrap();
}

fn lock(backend: &mut RuntimePlayBackend) {
    let world = &mut backend.session.as_mut().unwrap().app.world;
    let commands = world.resource_mut::<WindowCommands>();
    commands.set_cursor_grab(acacia_app::CursorLockMode::Locked);
    commands.set_cursor_visible(false);
}

/// The editor frees the game's cursor as a platform frees it: the game's
/// window holds the free cursor, and the game reads it so until it asks for
/// another.
#[test]
fn a_cursor_the_editor_frees_reads_free_to_the_game() {
    let locked = PlayCursor {
        visible: false,
        lock: PlayCursorLock::Locked,
        ..PlayCursor::FREE
    };
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&two_root_world(), Path::new(".")).unwrap();
    lock(&mut backend);
    backend.step(1).unwrap();
    assert_eq!(backend.cursor(), locked);

    backend.send_input(PlayInput::FreeCursor).unwrap();
    assert_eq!(backend.cursor(), PlayCursor::default());
    {
        let world = &backend.session.as_ref().unwrap().app.world;
        let state = world.resource::<WindowState>();
        assert_eq!(
            (state.cursor_grab, state.cursor_visible),
            (acacia_app::CursorLockMode::None, true),
            "the game reads its window's cursor as free"
        );
    }
    backend.step(1).unwrap();
    assert_eq!(
        backend.cursor(),
        PlayCursor::default(),
        "and does not take it back by itself"
    );

    lock(&mut backend);
    backend.step(1).unwrap();
    assert_eq!(
        backend.cursor(),
        locked,
        "a game that locks it again has it"
    );
    backend.exit().unwrap();
}

/// The shape the game asks its window's pointer for reaches the editor with
/// the rest of its cursor; a hidden pointer reaches it as one that does not
/// show.
#[test]
fn the_cursor_icon_the_game_asks_for_reaches_the_editor() {
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&two_root_world(), Path::new(".")).unwrap();
    let ask = |backend: &mut RuntimePlayBackend, icon: WindowCursorIcon| {
        let world = &mut backend.session.as_mut().unwrap().app.world;
        world.resource_mut::<WindowCommands>().set_cursor_icon(icon);
        backend.step(1).unwrap();
        backend.cursor()
    };
    assert_eq!(
        ask(&mut backend, WindowCursorIcon::Crosshair),
        PlayCursor {
            icon: PlayCursorIcon::Crosshair,
            ..PlayCursor::FREE
        }
    );
    assert_eq!(
        ask(&mut backend, WindowCursorIcon::Hidden),
        PlayCursor {
            visible: false,
            ..PlayCursor::FREE
        },
        "a hidden pointer is a cursor that does not show"
    );
    assert_eq!(
        ask(&mut backend, WindowCursorIcon::Default),
        PlayCursor::FREE,
        "and shows again as the arrow"
    );
    backend.exit().unwrap();
}

/// A managed reload that reattaches no script, as one whose scripts ask
/// the game's window for nothing as they start.
fn reload_quietly(_: &mut acacia_app::App) -> Result<ManagedPlayScriptReloadReport, String> {
    Ok(ManagedPlayScriptReloadReport {
        mode: ManagedPlayScriptReloadMode::Full,
        patch_requested_without_deltas: false,
        detached_scripts: 0,
        reattached_scripts: 0,
    })
}

/// A managed reload whose scripts lock the cursor as they start.
fn reload_locking(app: &mut acacia_app::App) -> Result<ManagedPlayScriptReloadReport, String> {
    app.world
        .resource_mut::<WindowCommands>()
        .set_cursor_grab(acacia_app::CursorLockMode::Locked);
    reload_quietly(app)
}

type ManagedReload = fn(&mut acacia_app::App) -> Result<ManagedPlayScriptReloadReport, String>;

/// Reload the session's scripts through `managed_reload`, and the cursor
/// the game then asks for.
fn reload(backend: &mut RuntimePlayBackend, managed_reload: ManagedReload) -> PlayCursor {
    backend
        .session
        .as_mut()
        .unwrap()
        .app
        .set_managed_reload_for_tests(managed_reload);
    backend.reload_scripts(Path::new(".")).unwrap();
    backend.step(1).unwrap();
    backend.cursor()
}

/// A reload starts the game's scripts over: the lock and the shape the old
/// scripts asked for do not outlive them, and the reloaded scripts have
/// what they ask for as they start.
#[test]
fn a_script_reload_starts_the_game_cursor_over() {
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&two_root_world(), Path::new(".")).unwrap();
    backend.session.as_mut().unwrap().scripting =
        Some(crate::full::session::ScriptingState::default());
    lock(&mut backend);
    {
        let world = &mut backend.session.as_mut().unwrap().app.world;
        world
            .resource_mut::<WindowCommands>()
            .set_cursor_icon(WindowCursorIcon::Crosshair);
    }
    backend.step(1).unwrap();
    assert_eq!(
        backend.cursor(),
        PlayCursor {
            visible: false,
            lock: PlayCursorLock::Locked,
            icon: PlayCursorIcon::Crosshair,
        }
    );

    assert_eq!(
        reload(&mut backend, reload_quietly),
        PlayCursor::FREE,
        "the old scripts' lock and shape do not outlive them"
    );
    {
        let world = &backend.session.as_ref().unwrap().app.world;
        let state = world.resource::<WindowState>();
        assert_eq!(
            (state.cursor_grab, state.cursor_visible, state.cursor_icon),
            (
                acacia_app::CursorLockMode::None,
                true,
                WindowCursorIcon::Default
            ),
            "the game reads its window's cursor as a new window's"
        );
    }

    assert_eq!(
        reload(&mut backend, reload_locking),
        PlayCursor {
            lock: PlayCursorLock::Locked,
            ..PlayCursor::FREE
        },
        "scripts that lock the cursor as they start have it"
    );
    backend.exit().unwrap();
}
