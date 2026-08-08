#[cfg(feature = "editor-package-acacia-timeline")]
use base64::Engine as _;
#[cfg(feature = "editor-package-acacia-timeline")]
use slint::ComponentHandle;

use crate::MainWindow;
#[cfg(feature = "editor-package-acacia-timeline")]
use crate::TimelineContract;
use acacia_editor_protocol::routes::TimelineScrubAction;
use acacia_editor_protocol::EditorHostResponse;

use super::action_context::ActionContext;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::live_response::encode_png;
use super::live_response::live_error_response;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::live_response::live_success_response;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::summarize;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::viewport_reflect::finish_timeline_scrub;

/// Drive one step of the remote timeline scrub lifecycle. Begin and update return
/// the sampled viewport frame; end always releases viewport ownership and restores
/// the authored scene. Every failure after begin also releases ownership, so a bad
/// remote request cannot freeze later inspector-to-viewport reflection.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn live_timeline_scrub(
    window: &MainWindow,
    actions: &ActionContext,
    action: TimelineScrubAction,
) -> EditorHostResponse {
    match action {
        TimelineScrubAction::End => {
            let restored = abort_live_timeline_scrub(window, actions);
            live_success_response(serde_json::json!({
                "action": "end",
                "restored": restored,
            }))
        }
        TimelineScrubAction::Begin { time } => {
            if actions.session().borrow().play_session_state().is_active() {
                return live_error_response(
                    "TimelineScrub cannot begin while play mode is active.",
                );
            }
            if actions.render().timeline_scrub_active() {
                abort_live_timeline_scrub(window, actions);
            }
            render_timeline_scrub_frame(window, actions, "begin", time)
        }
        TimelineScrubAction::Update { time } => {
            if !actions.render().timeline_scrub_active() {
                return live_error_response("TimelineScrub update requires an active begin.");
            }
            render_timeline_scrub_frame(window, actions, "update", time)
        }
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
fn render_timeline_scrub_frame(
    window: &MainWindow,
    actions: &ActionContext,
    action: &'static str,
    time: f32,
) -> EditorHostResponse {
    window
        .global::<TimelineContract>()
        .set_timeline_playhead_s(time);
    let scene = match actions.session().borrow().preview_timeline_scene(time) {
        Ok(scene) => scene,
        Err(err) => {
            return scrub_failure(
                window,
                actions,
                format!("TimelineScrub preview failed: {err}"),
            )
        }
    };
    let (bytes, width, height) = match actions.render().render_timeline_frame(&scene) {
        Ok(frame) => frame,
        Err(err) => {
            return scrub_failure(
                window,
                actions,
                format!("TimelineScrub reload failed: {err}"),
            )
        }
    };
    match encode_png(&bytes, width, height) {
        Ok(png) => {
            let (non_blank, mean_luma) = summarize(&bytes);
            let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
            live_success_response(serde_json::json!({
                "action": action,
                "time": time,
                "width": width,
                "height": height,
                "nonBlank": non_blank,
                "meanLuma": mean_luma,
                "pngBase64": encoded,
            }))
        }
        Err(err) => scrub_failure(
            window,
            actions,
            format!("TimelineScrub encode failed: {err}"),
        ),
    }
}

#[cfg(feature = "editor-package-acacia-timeline")]
fn scrub_failure(
    window: &MainWindow,
    actions: &ActionContext,
    message: String,
) -> EditorHostResponse {
    abort_live_timeline_scrub(window, actions);
    live_error_response(&message)
}

#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn abort_live_timeline_scrub(window: &MainWindow, actions: &ActionContext) -> bool {
    finish_timeline_scrub(
        window,
        actions.session(),
        actions.render(),
        actions.ui().floating_windows(),
    )
}

#[cfg(not(feature = "editor-package-acacia-timeline"))]
pub(super) fn live_timeline_scrub(
    _window: &MainWindow,
    _actions: &ActionContext,
    _action: TimelineScrubAction,
) -> EditorHostResponse {
    live_error_response("Timeline scrub preview is unavailable: acacia-timeline is not enabled.")
}

#[cfg(not(feature = "editor-package-acacia-timeline"))]
pub(super) fn abort_live_timeline_scrub(_window: &MainWindow, _actions: &ActionContext) -> bool {
    false
}
