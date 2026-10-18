use acacia_app::{App, ApplicationFocus, MinimalPlugins};
use acacia_ecs::{Phase, Resource, World};
use acacia_window::{
    WindowClipboardOutcome, WindowClipboardRequestId, WindowClipboardResult, WindowCommand,
    WindowCommands, WindowEventKind, WindowEvents, WindowState, Windows, PRIMARY_WINDOW_ID,
};

use super::runtime_config_with_packages;
use crate::{set_offscreen_screen, OffscreenScreen, PlayerOutput};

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
        app.world
            .get_resource::<acacia_window::NativeWindowHandles>()
            .is_none(),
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
        acacia_render::ScreenSize {
            width: 320,
            height: 180
        }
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
