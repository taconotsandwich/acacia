#[cfg(feature = "editor-package-acacia-timeline")]
use std::time::Duration;

#[cfg(feature = "editor-package-acacia-timeline")]
use base64::Engine as _;
#[cfg(feature = "editor-package-acacia-timeline")]
use slint::ComponentHandle;

#[cfg(feature = "editor-package-acacia-timeline")]
use crate::EditorBridge;
use crate::MainWindow;

#[cfg(feature = "editor-package-acacia-timeline")]
use super::live_response::encode_png;
use super::live_response::live_error_json;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::live_response::live_success_json;
#[cfg(not(feature = "editor-package-acacia-timeline"))]
use super::LiveHandles;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::{
    request_viewport_frames, summarize, LiveHandles, REFLECT, VIEWPORT_SETTLE_FRAME_REQUESTS,
};

/// Preview the selected timeline at scrub time `time` in the live world viewport
/// and return the rendered frame as a base64 PNG -- the headless twin of dragging
/// the playhead. The sampled scene is loaded into the world renderer (so the
/// on-screen viewport also shows the previewed pose; the world view does not
/// reload the authoring scene over it in edit mode), rendered synchronously, and
/// encoded. Read-only: editor state is never mutated, so a later World-hinted
/// edit (which calls `reflect_world_to_viewport`) restores the authored scene; a
/// `SelectAsset` alone does not -- its refresh hints carry no `World`, so the
/// sampled pose persists on the on-screen world view until the next such edit
/// (irrelevant to this route's headless callers, which only consume the returned
/// PNG). Drive a `SelectAsset` for the timeline first so the sampler has a
/// selection.
///
/// The on-screen timeline panel's playhead is moved to `time` to match (the UI
/// scrub TouchArea sets `timeline-playhead-s` then calls `timeline-scrub`; this
/// headless twin mirrors both), so the panel and the previewed pose stay in sync
/// for anyone watching the window.
#[cfg(feature = "editor-package-acacia-timeline")]
pub(super) fn live_scrub_timeline(window: &MainWindow, handles: &LiveHandles, time: f32) -> String {
    window
        .global::<EditorBridge>()
        .set_timeline_playhead_s(time);
    let scene = match handles.host.borrow().service().preview_timeline_scene(time) {
        Ok(scene) => scene,
        Err(err) => return live_error_json(&format!("scrub preview failed: {err}")),
    };
    let (bytes, width, height) = {
        let mut renderer = handles.renderer.borrow_mut();
        if let Err(err) = renderer.reload_world(&scene) {
            return live_error_json(&format!("scrub reload failed: {err}"));
        }
        REFLECT.with(|cell| {
            if let Some(reflect) = cell.borrow().as_ref() {
                *reflect.scrubbing.borrow_mut() = true;
            }
        });
        let mut bytes = renderer.render();
        if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
            bytes = frame;
        }
        (bytes, renderer.width(), renderer.height())
    };
    // Keep the previewed pose on the on-screen world view for the next few ticks.
    request_viewport_frames(
        &handles.viewport_frame_requests,
        VIEWPORT_SETTLE_FRAME_REQUESTS,
    );
    match encode_png(&bytes, width, height) {
        Ok(png) => {
            let (non_blank, mean_luma) = summarize(&bytes);
            let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
            live_success_json(serde_json::json!({
                "time": time,
                "width": width,
                "height": height,
                "nonBlank": non_blank,
                "meanLuma": mean_luma,
                "pngBase64": encoded,
            }))
        }
        Err(err) => live_error_json(&format!("scrub encode failed: {err}")),
    }
}

#[cfg(not(feature = "editor-package-acacia-timeline"))]
pub(super) fn live_scrub_timeline(
    _window: &MainWindow,
    _handles: &LiveHandles,
    _time: f32,
) -> String {
    live_error_json("Timeline scrub preview is unavailable: acacia-timeline is not enabled.")
}
