//! The screen an offscreen player shows its game. A player without a window
//! of its own still tells the game the size, scale and focus of the surface
//! its host presents the frames on, through the resources a windowed player
//! keeps for its window, so a script reads the same facts either way. The
//! cursor the game asks its window for is held there too, for the host to
//! show over the surface.

use acacia_app::{App, plugin::Plugin};
use acacia_ecs::{Resource, World};

/// The surface an offscreen player's host presents its frames on: its size in
/// pixels, its display scale, and whether it holds focus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OffscreenScreen {
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub focused: bool,
}

/// Reports an [`OffscreenScreen`] to the game in place of a window. The first
/// frame sees the screen as resized, and so does the first frame after the
/// host reports a new size or scale through [`set_offscreen_screen`]. Every
/// frame ends by taking the window commands the game queued, since no window
/// backend takes them here, and the cursor it asked for stays on its window.
pub struct OffscreenScreenPlugin(pub OffscreenScreen);

impl Plugin for OffscreenScreenPlugin {
    fn build(&self, app: &mut App) {
        app.add_resource(ReportedScreen {
            screen: self.0,
            resize_pending: true,
        });
        report(&mut app.world, self.0, true, false);
        app.add_exclusive_system(acacia_ecs::Phase::EarlyUpdate, begin_screen_frame);
        #[cfg(feature = "internal-window")]
        add_window_support(app);
    }
}

#[cfg(feature = "internal-window")]
fn add_window_support(app: &mut App) {
    // The host shows the game in a window of its own platform, so the
    // game may ask the pointer for what that platform's windows do --
    // except a picture: the host hears of the pointer only by shape
    // name, so it could never draw one, and a game gets its fallback.
    if app.world.get_resource::<acacia_window::PointerCapabilities>().is_none() {
        app.add_resource(acacia_window::PointerCapabilities {
            custom_images: false,
            ..acacia_winit::pointer_capabilities()
        });
    }
    app.add_resource(IgnoredWindowCommands::default());
    app.schedule.add_frame_end_system(take_window_commands);
}

/// Report the screen the host now presents on, before the frame that should
/// see it. A new size or scale reads as a resize on that frame, and a change
/// of focus arrives as the window's own focus event, the way a platform
/// reports it. A player that reports no offscreen screen ignores it.
pub fn set_offscreen_screen(world: &mut World, screen: OffscreenScreen) {
    let Some(mut reported) = world.get_resource_mut::<ReportedScreen>() else {
        return;
    };
    let previous = std::mem::replace(&mut reported.screen, screen);
    reported.resize_pending |=
        (previous.width, previous.height, previous.scale_factor) != (screen.width, screen.height, screen.scale_factor);
    let resized = reported.resize_pending;
    report(world, screen, resized, previous.focused != screen.focused);
}

/// The screen a headless player reports: the window its player settings ask
/// for, focused, since nothing can take the focus away from its game.
#[cfg(any(
    not(target_arch = "wasm32"),
    all(feature = "internal-window", not(feature = "server"))
))]
pub(crate) fn headless_screen(world: &World) -> OffscreenScreen {
    let settings = world
        .get_resource::<acacia_app::PlayerSettings>()
        .map(|settings| settings.clone())
        .unwrap_or_default();
    OffscreenScreen {
        width: settings.default_width,
        height: settings.default_height,
        scale_factor: 1.0,
        focused: true,
    }
}

/// Make the game's window the one the project's loaded player settings
/// describe, titled with the project's name. The game of an offscreen player
/// keeps the screen its host presents on.
pub fn apply_window_settings(world: &mut World, project_name: &str) {
    #[cfg(feature = "internal-window")]
    {
        acacia_window::engine::apply_player_settings(world, project_name);
        let reported = world
            .get_resource::<ReportedScreen>()
            .map(|reported| (reported.screen, reported.resize_pending));
        if let Some((screen, resized)) = reported {
            report(world, screen, resized, false);
        }
    }
    #[cfg(not(feature = "internal-window"))]
    let _ = (world, project_name);
}

/// The screen last reported, and whether the next frame is the first to see
/// it at its size.
struct ReportedScreen {
    screen: OffscreenScreen,
    resize_pending: bool,
}

impl Resource for ReportedScreen {}

/// A resize is seen for the one frame after it was reported.
fn begin_screen_frame(world: &mut World) {
    let resized = world
        .get_resource_mut::<ReportedScreen>()
        .is_some_and(|mut reported| std::mem::take(&mut reported.resize_pending));
    #[cfg(feature = "internal-window")]
    {
        use acacia_window::{PRIMARY_WINDOW_ID, WindowState, Windows};
        if let Some(mut state) = world.get_resource_mut::<WindowState>() {
            state.resized = resized;
        }
        if let Some(state) = world
            .get_resource_mut::<Windows>()
            .as_deref_mut()
            .and_then(|windows| windows.get_mut(PRIMARY_WINDOW_ID))
        {
            state.resized = resized;
        }
    }
    #[cfg(not(feature = "internal-window"))]
    let _ = resized;
}

fn report(world: &mut World, screen: OffscreenScreen, resized: bool, focus_changed: bool) {
    let screen = OffscreenScreen {
        width: screen.width.max(1),
        height: screen.height.max(1),
        ..screen
    };
    #[cfg(feature = "acacia-rendering")]
    world.insert_resource(acacia_render::ScreenSize::new(screen.width, screen.height));
    #[cfg(feature = "internal-window")]
    report_window(world, screen, resized, focus_changed);
    #[cfg(not(feature = "internal-window"))]
    let _ = (world, &screen, resized, focus_changed);
}

#[cfg(feature = "internal-window")]
fn report_window(world: &mut World, screen: OffscreenScreen, resized: bool, focus_changed: bool) {
    use acacia_window::{
        CurrentRenderWindow, PRIMARY_WINDOW_ID, WindowCommands, WindowEventKind, WindowEvents, WindowInputFrames,
        WindowState, Windows,
    };

    if world.get_resource::<WindowState>().is_none() {
        world.insert_resource(WindowState::default());
    }
    if world.get_resource::<Windows>().is_none() {
        let primary = world.resource::<WindowState>().clone();
        world.insert_resource(Windows::from_primary(primary));
    }
    if world.get_resource::<WindowCommands>().is_none() {
        world.insert_resource(WindowCommands::default());
    }
    if world.get_resource::<WindowEvents>().is_none() {
        world.insert_resource(WindowEvents::default());
    }
    if world.get_resource::<WindowInputFrames>().is_none() {
        world.insert_resource(WindowInputFrames::default());
    }
    world.insert_resource(CurrentRenderWindow(PRIMARY_WINDOW_ID));

    let primary = {
        let mut state = world.resource_mut::<WindowState>();
        state.id = PRIMARY_WINDOW_ID;
        state.width = screen.width;
        state.height = screen.height;
        state.scale_factor = screen.scale_factor;
        state.minimized = false;
        state.focused = screen.focused;
        state.resized = resized;
        state.clone()
    };
    world.resource_mut::<Windows>().sync_primary_state(&primary);
    if focus_changed {
        world
            .resource_mut::<WindowEvents>()
            .push(PRIMARY_WINDOW_ID, WindowEventKind::Focused(screen.focused));
    }
    // The application holds focus while any of its windows does.
    let focused = world.resource::<Windows>().any_focused();
    if world.get_resource::<acacia_app::ApplicationFocus>().is_none() {
        world.insert_resource(acacia_app::ApplicationFocus::default());
    }
    world
        .resource_mut::<acacia_app::ApplicationFocus>()
        .set_focused(focused);
}

/// The kinds of window command an offscreen player has said it ignores.
#[cfg(feature = "internal-window")]
#[derive(Default)]
struct IgnoredWindowCommands(Vec<&'static str>);

#[cfg(feature = "internal-window")]
impl Resource for IgnoredWindowCommands {}

/// Take the window commands the frame queued, so the queue never grows. The
/// player reaches no clipboard, so a clipboard request is answered as
/// unavailable rather than left waiting. A pointer command, and the cursor
/// the input API asks for, are held on the game's window, where the host
/// reads them. Every other command asks for something of a window the host
/// owns, so it is ignored, said once for each kind.
///
/// The player has no monitors, and says so by reporting an empty list once
/// it runs. From then on what a game asks of a monitor is refused where it
/// asks. A request made before that, while the startup world's scripts
/// attach, was taken as a windowed player takes one, so the window is left
/// reading what came of it.
#[cfg(feature = "internal-window")]
fn take_window_commands(world: &mut World) {
    use acacia_window::{
        PRIMARY_WINDOW_ID, WindowClipboardOutcome, WindowClipboardResult, WindowCommand, WindowCommands,
        WindowEventKind, WindowEvents,
    };

    let queued = world
        .get_resource_mut::<WindowCommands>()
        .map(|mut commands| std::mem::take(&mut commands.queue))
        .unwrap_or_default();
    for command in queued {
        if let WindowCommand::SetMonitor { id, .. }
        | WindowCommand::SetVideoMode { id, .. }
        | WindowCommand::SetFullscreen {
            id,
            mode: acacia_app::WindowMode::Exclusive,
        } = &command
        {
            leave_monitor_request(world, *id);
        }
        let kind = match command {
            WindowCommand::ReadClipboardText { id, request }
            | WindowCommand::WriteClipboardText { id, request, .. } => {
                if let Some(mut events) = world.get_resource_mut::<WindowEvents>() {
                    events.push(
                        id,
                        WindowEventKind::Clipboard(WindowClipboardResult {
                            request,
                            outcome: WindowClipboardOutcome::Unavailable,
                        }),
                    );
                }
                continue;
            }
            WindowCommand::SetCursorVisible { id, .. }
            | WindowCommand::SetCursorGrab { id, .. }
            | WindowCommand::SetCursorIcon { id, .. }
            | WindowCommand::SetCursorImage { id, .. } => {
                hold_pointer(world, id, &command);
                continue;
            }
            WindowCommand::Create { .. } => "Create",
            WindowCommand::SetTitle { .. } => "SetTitle",
            WindowCommand::SetSize { .. } => "SetSize",
            WindowCommand::SetMinSize { .. } => "SetMinSize",
            WindowCommand::SetMaxSize { .. } => "SetMaxSize",
            WindowCommand::SetPosition { .. } => "SetPosition",
            WindowCommand::SetMaximized { .. } => "SetMaximized",
            WindowCommand::SetDocumentEdited { .. } => "SetDocumentEdited",
            WindowCommand::SetFullscreen { .. } => "SetFullscreen",
            WindowCommand::SetMonitor { .. } => "SetMonitor",
            WindowCommand::SetVideoMode { .. } => "SetVideoMode",
            WindowCommand::SetResizable { .. } => "SetResizable",
            WindowCommand::SetPresentMode { .. } => "SetPresentMode",
            WindowCommand::SetTextInputEnabled { .. } => "SetTextInputEnabled",
            WindowCommand::SetTextInputPurpose { .. } => "SetTextInputPurpose",
            WindowCommand::SetImeCandidateArea { .. } => "SetImeCandidateArea",
            WindowCommand::SetTheme { .. } => "SetTheme",
            WindowCommand::SetKeepScreenAwake { .. } => "SetKeepScreenAwake",
            WindowCommand::SetAllowedOrientations { .. } => "SetAllowedOrientations",
            WindowCommand::SetIcon { .. } => "SetIcon",
            WindowCommand::RequestClose { .. } => "RequestClose",
            WindowCommand::RequestAttention { .. } => "RequestAttention",
            WindowCommand::Focus { .. } => "Focus",
        };
        let Some(mut ignored) = world.get_resource_mut::<IgnoredWindowCommands>() else {
            continue;
        };
        if !ignored.0.contains(&kind) {
            ignored.0.push(kind);
            tracing::debug!("an offscreen player has no window of its own and ignores {kind} window commands");
        }
    }
    let mut asked = acacia_window::take_input_cursor_request(world, PRIMARY_WINDOW_ID).map_or_else(Vec::new, Vec::from);
    asked.extend(acacia_window::take_input_cursor_appearance_commands(
        world,
        PRIMARY_WINDOW_ID,
    ));
    if !asked.is_empty() {
        for command in &asked {
            hold_pointer(world, PRIMARY_WINDOW_ID, command);
        }
        acacia_window::report_input_cursor(world);
    }
    acacia_window::engine::report_monitors(world, Vec::new());
}

/// Write on window `id` what came of a request made of a monitor before the
/// player said it has none: the window is on no monitor and holds no video
/// mode, and exclusive fullscreen fell back to borderless, as a windowed
/// player's backend falls back where the platform has no exclusive.
#[cfg(feature = "internal-window")]
fn leave_monitor_request(world: &mut World, id: acacia_core::WindowId) {
    use acacia_window::{PRIMARY_WINDOW_ID, WindowState, Windows};

    fn settle(state: &mut WindowState) {
        state.monitor = None;
        state.video_mode = None;
        if state.fullscreen == acacia_app::WindowMode::Exclusive {
            state.fullscreen = acacia_app::WindowMode::Borderless;
        }
    }
    if let Some(mut windows) = world.get_resource_mut::<Windows>()
        && let Some(state) = windows.get_mut(id)
    {
        settle(state);
    }
    if id == PRIMARY_WINDOW_ID
        && let Some(mut state) = world.get_resource_mut::<WindowState>()
    {
        settle(&mut state);
    }
}

/// Hold a pointer command on window `id`, as a windowed player's backend
/// keeps what it applied. What the host's windows cannot do is refused, as
/// it is there.
#[cfg(feature = "internal-window")]
fn hold_pointer(world: &mut World, id: acacia_core::WindowId, command: &acacia_window::WindowCommand) {
    use acacia_window::{PRIMARY_WINDOW_ID, PointerCapabilities, WindowState, Windows};

    let Some(operation) = command.pointer_operation() else {
        return;
    };
    let capabilities = world
        .get_resource::<PointerCapabilities>()
        .map(|capabilities| *capabilities)
        .unwrap_or_default();
    if let Err(error) = capabilities.action(operation) {
        tracing::error!(window = id.value(), ?operation, %error, "pointer command failed");
        return;
    }
    if let Some(state) = world
        .get_resource_mut::<Windows>()
        .as_deref_mut()
        .and_then(|windows| windows.get_mut(id))
    {
        state.record_pointer_command(command);
    }
    if id == PRIMARY_WINDOW_ID
        && let Some(mut state) = world.get_resource_mut::<WindowState>()
    {
        state.record_pointer_command(command);
    }
}

#[cfg(test)]
#[path = "tests/offscreen_screen_plugin.rs"]
mod tests;
