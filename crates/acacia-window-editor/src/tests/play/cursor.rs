//! The cursor the game asks its window for, as Play reports it to the editor.

use acacia_core::CursorLockMode;
use acacia_editor_play::{PlayCursor, PlayInput};
use acacia_runtime::ManagedPlayScriptReloadReport;
use acacia_scripting_core::ScriptReloadMode;
use acacia_window::{CursorIcon, WindowCommands, WindowState};

use super::*;

#[test]
fn the_cursor_is_the_one_the_game_asks_its_window_for() {
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    let mut backend = backend();
    assert_eq!(backend.cursor(), PlayCursor::default(), "no game asks for a cursor");
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();
    assert_eq!(
        backend.cursor(),
        PlayCursor::default(),
        "a game that asked for nothing has the free cursor"
    );

    {
        let world = backend.play_session_mut().unwrap().world_mut();
        let mut commands = world.resource_mut::<WindowCommands>();
        commands.set_cursor_grab(CursorLockMode::Locked);
        commands.set_cursor_visible(false);
    }
    backend.step(1).unwrap();

    assert_eq!(
        backend.cursor(),
        PlayCursor {
            visible: false,
            lock: CursorLockMode::Locked,
            ..PlayCursor::FREE
        }
    );
    backend.exit().unwrap();
}

fn lock(backend: &mut RuntimePlayBackend) {
    let world = backend.play_session_mut().unwrap().world_mut();
    let mut commands = world.resource_mut::<WindowCommands>();
    commands.set_cursor_grab(CursorLockMode::Locked);
    commands.set_cursor_visible(false);
}

/// The editor frees the game's cursor as a platform frees it: the game's
/// window holds the free cursor, and the game reads it so until it asks for
/// another.
#[test]
fn a_cursor_the_editor_frees_reads_free_to_the_game() {
    let locked = PlayCursor {
        visible: false,
        lock: CursorLockMode::Locked,
        ..PlayCursor::FREE
    };
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    let mut backend = backend();
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();
    lock(&mut backend);
    backend.step(1).unwrap();
    assert_eq!(backend.cursor(), locked);

    backend.send_input(PlayInput::FreeCursor).unwrap();
    assert_eq!(backend.cursor(), PlayCursor::default());
    {
        let world = backend.play_session().unwrap().world();
        let state = world.resource::<WindowState>();
        assert_eq!(
            (state.cursor_grab, state.cursor_visible),
            (CursorLockMode::None, true),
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
    assert_eq!(backend.cursor(), locked, "a game that locks it again has it");
    backend.exit().unwrap();
}

/// A freed cursor shows in the shape it had, and as the arrow when that
/// shape hid it.
#[test]
fn a_cursor_the_editor_frees_shows_whatever_its_shape_was() {
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    let mut backend = backend();
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();
    for (icon, freed) in [
        (CursorIcon::Hidden, CursorIcon::Default),
        (CursorIcon::Crosshair, CursorIcon::Crosshair),
    ] {
        backend
            .play_session_mut()
            .unwrap()
            .world_mut()
            .resource_mut::<WindowCommands>()
            .set_cursor_icon(icon);
        backend.step(1).unwrap();

        backend.send_input(PlayInput::FreeCursor).unwrap();
        assert_eq!(
            backend.cursor(),
            PlayCursor {
                icon: freed,
                ..PlayCursor::FREE
            }
        );
    }
    backend.exit().unwrap();
}

/// The shape the game asks its window's pointer for reaches the editor with
/// the rest of its cursor; a hidden pointer reaches it as one that does not
/// show.
#[test]
fn the_cursor_icon_the_game_asks_for_reaches_the_editor() {
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    let mut backend = backend();
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();
    let ask = |backend: &mut RuntimePlayBackend, icon: CursorIcon| {
        let world = backend.play_session_mut().unwrap().world_mut();
        world.resource_mut::<WindowCommands>().set_cursor_icon(icon);
        backend.step(1).unwrap();
        backend.cursor()
    };
    assert_eq!(
        ask(&mut backend, CursorIcon::Crosshair),
        PlayCursor {
            icon: CursorIcon::Crosshair,
            ..PlayCursor::FREE
        }
    );
    assert_eq!(
        ask(&mut backend, CursorIcon::Hidden),
        PlayCursor {
            visible: false,
            ..PlayCursor::FREE
        },
        "a hidden pointer is a cursor that does not show"
    );
    assert_eq!(
        ask(&mut backend, CursorIcon::Default),
        PlayCursor::FREE,
        "and shows again as the arrow"
    );
    backend.exit().unwrap();
}

/// A managed reload that reattaches no script, as one whose scripts ask
/// the game's window for nothing as they start.
fn reload_quietly(
    app: &mut acacia_app::App,
    before_reattach: &mut dyn FnMut(&mut acacia_ecs::World),
) -> Result<ManagedPlayScriptReloadReport, String> {
    before_reattach(&mut app.world);
    Ok(ManagedPlayScriptReloadReport {
        mode: ScriptReloadMode::Full,
        patch_requested_without_deltas: false,
        detached_scripts: 0,
        reattached_scripts: 0,
    })
}

/// A managed reload whose scripts lock the cursor as they start.
fn reload_locking(
    app: &mut acacia_app::App,
    before_reattach: &mut dyn FnMut(&mut acacia_ecs::World),
) -> Result<ManagedPlayScriptReloadReport, String> {
    let report = reload_quietly(app, before_reattach)?;
    app.world
        .resource_mut::<WindowCommands>()
        .set_cursor_grab(CursorLockMode::Locked);
    Ok(report)
}

type ManagedReload =
    fn(&mut acacia_app::App, &mut dyn FnMut(&mut acacia_ecs::World)) -> Result<ManagedPlayScriptReloadReport, String>;

/// Reload the session's scripts through `managed_reload`, and the cursor
/// the game then asks for.
fn reload(backend: &mut RuntimePlayBackend, managed_reload: ManagedReload) -> PlayCursor {
    backend
        .play_session_mut()
        .unwrap()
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
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    let mut backend = backend();
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();
    backend.play_session_mut().unwrap().mark_scripts_running_for_tests();
    lock(&mut backend);
    {
        let world = backend.play_session_mut().unwrap().world_mut();
        world
            .resource_mut::<WindowCommands>()
            .set_cursor_icon(CursorIcon::Crosshair);
    }
    backend.step(1).unwrap();
    assert_eq!(
        backend.cursor(),
        PlayCursor {
            visible: false,
            lock: CursorLockMode::Locked,
            icon: CursorIcon::Crosshair,
        }
    );

    assert_eq!(
        reload(&mut backend, reload_quietly),
        PlayCursor::FREE,
        "the old scripts' lock and shape do not outlive them"
    );
    {
        let world = backend.play_session().unwrap().world();
        let state = world.resource::<WindowState>();
        assert_eq!(
            (state.cursor_grab, state.cursor_visible, state.cursor_icon),
            (CursorLockMode::None, true, CursorIcon::Default),
            "the game reads its window's cursor as a new window's"
        );
    }

    assert_eq!(
        reload(&mut backend, reload_locking),
        PlayCursor {
            lock: CursorLockMode::Locked,
            ..PlayCursor::FREE
        },
        "scripts that lock the cursor as they start have it"
    );
    backend.exit().unwrap();
}

fn reload_refused(
    _: &mut acacia_app::App,
    _: &mut dyn FnMut(&mut acacia_ecs::World),
) -> Result<ManagedPlayScriptReloadReport, String> {
    Err("the rebuilt scripts cannot be loaded".to_owned())
}

/// A refused reload leaves the running scripts and their cursor alone.
#[test]
fn a_refused_script_reload_keeps_the_game_cursor() {
    let locked_crosshair = PlayCursor {
        visible: false,
        lock: CursorLockMode::Locked,
        icon: CursorIcon::Crosshair,
    };
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    let mut backend = backend();
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();
    backend.play_session_mut().unwrap().mark_scripts_running_for_tests();
    lock(&mut backend);
    backend
        .play_session_mut()
        .unwrap()
        .world_mut()
        .resource_mut::<WindowCommands>()
        .set_cursor_icon(CursorIcon::Crosshair);
    backend.step(1).unwrap();
    assert_eq!(backend.cursor(), locked_crosshair);

    backend
        .play_session_mut()
        .unwrap()
        .set_managed_reload_for_tests(reload_refused);
    assert!(backend.reload_scripts(Path::new(".")).is_err());

    assert_eq!(
        backend.cursor(),
        locked_crosshair,
        "a refused reload leaves the game's cursor as it was"
    );
    {
        let world = backend.play_session().unwrap().world();
        let state = world.resource::<WindowState>();
        assert_eq!(
            (state.cursor_grab, state.cursor_visible, state.cursor_icon),
            (CursorLockMode::Locked, false, CursorIcon::Crosshair),
            "the game still reads its window's cursor as locked and hidden"
        );
    }
    backend.step(1).unwrap();
    assert_eq!(backend.cursor(), locked_crosshair);
    backend.exit().unwrap();
}

/// A project whose player opens with the cursor locked has it locked in Play,
/// and a reload starts its game over with that cursor.
#[test]
fn play_starts_and_reloads_with_the_cursor_the_project_opens_with() {
    let locked = PlayCursor {
        lock: CursorLockMode::Locked,
        ..PlayCursor::FREE
    };
    let project = acacia_editor_runtime::test_support::TestProjectDir::new();
    acacia_editor_runtime::test_support::write_test_setting(
        project.path(),
        "settings/player/player.acaciadata",
        "default_cursor_lock_mode = \"locked\"\n",
    );
    let mut backend = backend();
    backend
        .enter(PlaySessionStart::new(&two_root_world(), project.path()))
        .unwrap();
    assert_eq!(backend.cursor(), locked);

    backend.play_session_mut().unwrap().mark_scripts_running_for_tests();
    backend.send_input(PlayInput::FreeCursor).unwrap();
    assert_eq!(backend.cursor(), PlayCursor::FREE, "the user can still free it");
    assert_eq!(reload(&mut backend, reload_quietly), locked);
    backend.exit().unwrap();
}
