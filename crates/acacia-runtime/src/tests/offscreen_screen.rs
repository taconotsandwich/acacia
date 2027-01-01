use acacia_app::{App, ApplicationFocus, MinimalPlugins};
use acacia_ecs::{Phase, Resource, World};
use acacia_window::{
    PRIMARY_WINDOW_ID, WindowClipboardOutcome, WindowClipboardRequestId, WindowClipboardResult, WindowCommand,
    WindowCommands, WindowEventKind, WindowEvents, WindowState, Windows,
};

use super::runtime_config_with_packages;
use crate::{OffscreenScreen, PlayerOutput, set_offscreen_screen};

/// What a game system saw of its window on each frame.
#[derive(Debug, Default)]
struct SeenScreens(Vec<SeenScreen>);

impl Resource for SeenScreens {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SeenScreen {
    width: u32,
    height: u32,
    scale_factor: f64,
    focused: bool,
    resized: bool,
}

fn see_screen(world: &mut World) {
    let seen = {
        let state = world.resource::<WindowState>();
        SeenScreen {
            width: state.width,
            height: state.height,
            scale_factor: state.scale_factor,
            focused: state.focused,
            resized: state.resized,
        }
    };
    world.resource_mut::<SeenScreens>().0.push(seen);
}

fn last_seen(app: &App) -> SeenScreen {
    *app.world
        .resource::<SeenScreens>()
        .0
        .last()
        .expect("the game saw a frame")
}

const SCREEN: OffscreenScreen = OffscreenScreen {
    width: 320,
    height: 180,
    scale_factor: 2.0,
    focused: true,
};

fn offscreen_player() -> App {
    let mut config = runtime_config_with_packages(&["acacia-core", "acacia-window"]);
    config.output = PlayerOutput::Offscreen(SCREEN);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    crate::plugins::tail::add_platform_tail_plugins(&mut app, &config);
    app.add_resource(SeenScreens::default());
    app.add_exclusive_system(Phase::Update, see_screen);
    app
}

#[test]
fn offscreen_player_reports_the_screen_its_host_presents_on() {
    let mut app = offscreen_player();
    assert!(
        app.world.get_resource::<acacia_window::NativeWindowHandles>().is_none(),
        "an offscreen player opens no window"
    );

    app.update();
    assert_eq!(
        last_seen(&app),
        SeenScreen {
            width: 320,
            height: 180,
            scale_factor: 2.0,
            focused: true,
            resized: true,
        },
        "the first frame sees the screen the player was built for"
    );
    #[cfg(feature = "acacia-rendering")]
    assert_eq!(
        *app.world.resource::<acacia_render::ScreenSize>(),
        acacia_render::ScreenSize::new(320, 180)
    );
    app.update();
    assert!(!last_seen(&app).resized, "a resize is seen for one frame");

    set_offscreen_screen(
        &mut app.world,
        OffscreenScreen {
            width: 640,
            height: 360,
            ..SCREEN
        },
    );
    app.update();
    assert_eq!(
        last_seen(&app),
        SeenScreen {
            width: 640,
            height: 360,
            scale_factor: 2.0,
            focused: true,
            resized: true,
        }
    );
    let primary = app.world.resource::<Windows>().primary().unwrap().clone();
    assert_eq!((primary.width, primary.height), (640, 360));
    app.update();
    assert!(!last_seen(&app).resized);
}

#[test]
fn offscreen_focus_reaches_the_game_as_the_windows_focus_event() {
    let mut app = offscreen_player();
    app.update();
    app.world.resource_mut::<WindowEvents>().clear();

    set_offscreen_screen(
        &mut app.world,
        OffscreenScreen {
            focused: false,
            ..SCREEN
        },
    );
    let events = app
        .world
        .resource::<WindowEvents>()
        .queue
        .iter()
        .map(|event| (event.id, event.kind.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        events,
        vec![(PRIMARY_WINDOW_ID, WindowEventKind::Focused(false))],
        "the host's focus change arrives before the frame that should see it"
    );
    assert!(!app.world.resource::<ApplicationFocus>().focused());
    app.update();
    let seen = last_seen(&app);
    assert!(!seen.focused);
    assert!(!seen.resized, "focus alone is not a resize");
}

/// Retitle the window every frame, as a script showing its score in the
/// title bar does.
fn retitle_window(world: &mut World) {
    let frame = world.resource::<SeenScreens>().0.len();
    world
        .resource_mut::<WindowCommands>()
        .set_title(format!("frame {frame}"));
}

#[test]
fn offscreen_player_drains_the_window_commands_a_game_sends_every_frame() {
    let mut app = offscreen_player();
    app.add_exclusive_system(Phase::Update, retitle_window);
    for _ in 0..8 {
        app.update();
    }
    assert_eq!(app.world.resource::<SeenScreens>().0.len(), 8);
    assert_eq!(
        app.world.resource::<WindowCommands>().queue,
        Vec::new(),
        "an offscreen player let its window commands pile up"
    );
}

#[test]
fn offscreen_player_answers_a_clipboard_request_as_unavailable() {
    let mut app = offscreen_player();
    app.update();
    app.world.resource_mut::<WindowEvents>().clear();
    let request = WindowClipboardRequestId(7);
    app.world
        .resource_mut::<WindowCommands>()
        .queue
        .push(WindowCommand::ReadClipboardText {
            id: PRIMARY_WINDOW_ID,
            request,
        });

    app.update();
    let events = app
        .world
        .resource::<WindowEvents>()
        .queue
        .iter()
        .map(|event| (event.id, event.kind.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        events,
        vec![(
            PRIMARY_WINDOW_ID,
            WindowEventKind::Clipboard(WindowClipboardResult {
                request,
                outcome: WindowClipboardOutcome::Unavailable,
            })
        )],
        "a player with no clipboard of its own answers the request so it does not wait on it"
    );
}

/// The cursor the game's window holds, as `(grab, visible)` in its own
/// state and in the window list.
fn held_cursor(app: &App) -> [(acacia_core::CursorLockMode, bool); 2] {
    let state = app.world.resource::<WindowState>();
    let windows = app.world.resource::<Windows>();
    let listed = windows.get(PRIMARY_WINDOW_ID).expect("the primary window is listed");
    [
        (state.cursor_grab, state.cursor_visible),
        (listed.cursor_grab, listed.cursor_visible),
    ]
}

/// A game that locks and hides its cursor through its window holds it there,
/// where the host reads the cursor to show it the way the game asked.
#[test]
fn offscreen_player_holds_the_cursor_the_game_asks_its_window_for() {
    let mut app = offscreen_player();
    app.update();
    let mut commands = app.world.resource_mut::<WindowCommands>();
    commands.set_cursor_grab(acacia_core::CursorLockMode::Locked);
    commands.set_cursor_visible(false);

    app.update();
    assert_eq!(
        held_cursor(&app),
        [(acacia_core::CursorLockMode::Locked, false); 2],
        "the game's window holds the cursor it asked for"
    );
    assert_eq!(app.world.resource::<WindowCommands>().queue, Vec::new());

    // A frame that reports the screen again keeps what the game asked for.
    set_offscreen_screen(&mut app.world, SCREEN);
    app.update();
    assert_eq!(held_cursor(&app), [(acacia_core::CursorLockMode::Locked, false); 2]);
}

/// The input API's cursor request reaches the window, as a windowed player
/// applies it, and is taken so it is not asked again.
#[cfg(feature = "acacia-input")]
#[test]
fn offscreen_player_holds_the_cursor_the_input_api_asks_for() {
    let mut app = offscreen_player();
    let mut cursor = acacia_input::CursorState::new();
    cursor.lock_mode = acacia_core::CursorLockMode::Locked;
    cursor.visible = false;
    cursor.dirty = true;
    app.world.insert_resource(cursor);

    app.update();
    assert_eq!(held_cursor(&app), [(acacia_core::CursorLockMode::Locked, false); 2]);
    let cursor = app.world.resource::<acacia_input::CursorState>();
    assert!(!cursor.dirty, "a request is taken once");
    assert_eq!(cursor.lock_mode, acacia_core::CursorLockMode::Locked);
}

/// The shape the input API gives the pointer reaches the window too, in a
/// game with no UI to pass it on.
#[cfg(feature = "acacia-input")]
#[test]
fn offscreen_player_holds_the_cursor_shape_the_input_api_asks_for() {
    use acacia_input::cursor::{CursorIcon, CursorRequest};

    let mut app = offscreen_player();
    app.world.insert_resource(acacia_input::CursorState::new());
    for (icon, shows) in [
        (CursorIcon::Crosshair, true),
        (CursorIcon::Hidden, false),
        (CursorIcon::Default, true),
    ] {
        app.world
            .resource_mut::<acacia_input::CursorState>()
            .set_window_appearance(PRIMARY_WINDOW_ID.value(), Some(&CursorRequest::Icon(icon)), false);
        app.update();
        let state = app.world.resource::<WindowState>().clone();
        assert_eq!((state.cursor_icon, state.shows_cursor()), (icon, shows));
        assert_eq!(app.world.resource::<Windows>().primary(), Some(&state));
    }
}

#[test]
fn offscreen_player_disables_custom_cursor_images() {
    let app = offscreen_player();
    let expected = acacia_window::PointerCapabilities {
        custom_images: false,
        ..acacia_winit::pointer_capabilities()
    };
    let capabilities = *app.world.resource::<acacia_window::PointerCapabilities>();
    assert_eq!(capabilities, expected);
    assert!(
        capabilities
            .action(acacia_window::PointerOperation::CustomImage { reset: false })
            .is_err()
    );
}

/// What the game's window reads of its monitor, as `(monitor, mode, video
/// mode)` in its own state and in the window list.
fn held_display(app: &App) -> [(Option<String>, acacia_app::WindowMode, Option<acacia_window::VideoMode>); 2] {
    let state = app.world.resource::<WindowState>();
    let windows = app.world.resource::<Windows>();
    let listed = windows.get(PRIMARY_WINDOW_ID).expect("the primary window is listed");
    [
        (state.monitor.clone(), state.fullscreen, state.video_mode),
        (listed.monitor.clone(), listed.fullscreen, listed.video_mode),
    ]
}

/// A saved display choice applied before the player runs is taken as a
/// windowed player takes it, and the window then reads what came of it. Once
/// the player has said it has no monitors, asking for one is refused.
#[test]
fn offscreen_player_has_no_monitors_and_refuses_what_is_asked_of_one() {
    use acacia_app::WindowMode;
    use acacia_window::engine::write_window;
    use acacia_window::{Monitors, VideoMode, WindowError};

    let id = PRIMARY_WINDOW_ID;
    let mode = VideoMode {
        width: 1920,
        height: 1080,
        refresh_rate_millihertz: 60_000,
    };
    let to_monitor = || WindowCommand::SetMonitor {
        id,
        name: "DP-1".to_string(),
    };
    let exclusive = WindowCommand::SetFullscreen {
        id,
        mode: WindowMode::Exclusive,
    };
    let settled = || (None, WindowMode::Borderless, None);

    for asked in [
        vec![to_monitor(), WindowCommand::SetVideoMode { id, mode }],
        vec![exclusive.clone()],
    ] {
        let mut app = offscreen_player();
        assert!(app.world.get_resource::<Monitors>().is_none());
        for command in asked {
            write_window(&mut app.world, command).expect("no list is there to refuse by");
        }
        assert_eq!(app.world.resource::<WindowState>().fullscreen, WindowMode::Exclusive);

        app.update();
        assert_eq!(held_display(&app), [settled(), settled()]);
        assert_eq!(app.world.resource::<WindowCommands>().queue, Vec::new());
        {
            let monitors = app.world.resource::<Monitors>();
            assert_eq!((monitors.generation(), monitors.list().len()), (1, 0));
        }

        assert_eq!(
            write_window(&mut app.world, to_monitor()),
            Err(WindowError::UnknownMonitor("DP-1".to_string()))
        );
        assert_eq!(
            write_window(&mut app.world, WindowCommand::SetVideoMode { id, mode }),
            Err(WindowError::UnsupportedExclusiveFullscreen)
        );
        assert_eq!(
            write_window(&mut app.world, exclusive.clone()),
            Err(WindowError::UnsupportedExclusiveFullscreen)
        );
        app.update();
        assert_eq!(app.world.resource::<Monitors>().generation(), 1);
        assert_eq!(held_display(&app), [settled(), settled()]);
    }
}

/// A window the game leaves borderless stays so: only what was asked of a
/// monitor is settled.
#[test]
fn offscreen_player_keeps_the_mode_of_a_window_that_asked_nothing_of_a_monitor() {
    use acacia_app::WindowMode;

    let mut app = offscreen_player();
    app.world
        .resource_mut::<WindowCommands>()
        .queue
        .push(WindowCommand::SetFullscreen {
            id: PRIMARY_WINDOW_ID,
            mode: WindowMode::Borderless,
        });
    app.world.resource_mut::<WindowState>().monitor = Some("held".to_string());

    app.update();
    assert_eq!(app.world.resource::<WindowState>().monitor.as_deref(), Some("held"));
}

/// The game reads the window its project describes, on the screen its host
/// presents on.
#[test]
fn offscreen_player_reports_the_projects_window_settings_on_its_own_screen() {
    let mut app = offscreen_player();
    app.world.insert_resource(acacia_app::PlayerSettings {
        default_width: 1280,
        default_height: 720,
        fullscreen_mode: acacia_app::WindowMode::Borderless,
        present_mode: acacia_app::PresentMode::Mailbox,
        default_cursor_lock_mode: acacia_core::CursorLockMode::Locked,
        ..acacia_app::PlayerSettings::default()
    });

    crate::apply_window_settings(&mut app.world, "Harbour");
    app.update();

    let seen = last_seen(&app);
    assert_eq!((seen.width, seen.height, seen.scale_factor), (320, 180, 2.0));
    assert!(seen.resized, "the first frame still sees the screen as new");
    let state = app.world.resource::<WindowState>().clone();
    assert_eq!(state.title, "Harbour");
    assert_eq!(state.fullscreen, acacia_app::WindowMode::Borderless);
    assert_eq!(state.present_mode, acacia_app::PresentMode::Mailbox);
    assert_eq!(state.cursor_grab, acacia_core::CursorLockMode::Locked);
    assert_eq!(app.world.resource::<Windows>().primary(), Some(&state));
}

/// A headless game's window takes the size its project's settings ask for
/// once they are in. A host that presents the frames keeps its own.
#[test]
fn a_composition_sizes_the_window_of_a_headless_game_by_its_settings() {
    for (output, expected) in [
        (PlayerOutput::Headless, (1280, 720, 1.0)),
        (PlayerOutput::Offscreen(SCREEN), (320, 180, 2.0)),
    ] {
        let mut app = offscreen_player();
        app.world.insert_resource(acacia_app::PlayerSettings {
            default_width: 1280,
            default_height: 720,
            ..acacia_app::PlayerSettings::default()
        });
        let composition = crate::PlayerComposition::new(Vec::new(), Default::default(), output);

        composition.apply_window_settings(&mut app, "Harbour");
        app.update();

        let seen = last_seen(&app);
        assert_eq!((seen.width, seen.height, seen.scale_factor), expected, "{output:?}");
        assert!(seen.focused);
        assert_eq!(app.world.resource::<WindowState>().title, "Harbour");
    }
}
