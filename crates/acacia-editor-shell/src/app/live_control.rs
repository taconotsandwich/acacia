use acacia_editor::protocol;

use crate::MainWindow;

use super::apply_refresh;
use super::live_capture::live_render_frame;
use super::live_editor_control::{
    live_build_scripts, live_dock_select_panel, live_reload_scripts, live_select_asset,
};
use super::live_game_view_control::{
    live_game_view_input_state, live_game_view_play, live_game_view_send_input,
    live_game_view_send_text,
};
use super::live_response::live_error_json;
use super::live_route::{parse_live_route, LiveRoute};
use super::live_timeline_control::live_scrub_timeline;

/// Run one live-control request line on the UI thread: dispatch it against the
/// live host, then repaint exactly as a UI action would, and return the encoded
/// response line. Wrapped in `catch_unwind` so a dispatch panic still yields a
/// reply -- the transport reader must never deadlock waiting for one.
pub(super) fn control_dispatch_on_ui(window: &MainWindow, line: &str) -> String {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::LIVE.with(|cell| {
            let guard = cell.borrow();
            let Some(handles) = guard.as_ref() else {
                return protocol::session_error_json("live control handles are not installed");
            };
            // Live-only routes act on the renderer / play state the window owns;
            // everything else is a generic editor host dispatch that repaints via
            // `apply_refresh` so a human watching sees the agent's edit land live.
            match parse_live_route(line) {
                Some(LiveRoute::RenderFrame {
                    surface,
                    width,
                    height,
                }) => live_render_frame(window, handles, surface, width, height),
                Some(LiveRoute::GameViewPlay(action)) => {
                    live_game_view_play(window, handles, action)
                }
                Some(LiveRoute::GameViewSendText(text)) => live_game_view_send_text(handles, &text),
                Some(LiveRoute::GameViewSendInput(keys)) => match keys {
                    Ok(keys) => live_game_view_send_input(handles, &keys),
                    Err(err) => live_error_json(&err),
                },
                Some(LiveRoute::GameViewInputState) => live_game_view_input_state(handles),
                Some(LiveRoute::DockSelectPanel(panel)) => {
                    live_dock_select_panel(window, handles, &panel)
                }
                Some(LiveRoute::BuildScripts) => live_build_scripts(window, handles),
                Some(LiveRoute::ScriptReload) => live_reload_scripts(window, handles),
                Some(LiveRoute::SelectAsset { path }) => live_select_asset(window, handles, &path),
                Some(LiveRoute::ScrubTimeline { time }) => {
                    live_scrub_timeline(window, handles, time)
                }
                None => {
                    let outcome = {
                        let mut host = handles.host.borrow_mut();
                        protocol::dispatch_session_line(&mut host, line)
                    };
                    apply_refresh(window, &handles.host, &outcome.hints);
                    outcome.json
                }
            }
        })
    }))
    .unwrap_or_else(|_| protocol::session_error_json("live editor request panicked"))
}
