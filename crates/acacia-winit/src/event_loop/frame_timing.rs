#[cfg(target_arch = "wasm32")]
use acacia_app::PlayerSettings;
#[cfg(any(not(target_arch = "wasm32"), test))]
use acacia_app::PresentMode;
#[cfg(any(target_arch = "wasm32", test))]
use acacia_app::WebRenderScaleMode;
#[cfg(any(not(target_arch = "wasm32"), test))]
use std::time::{Duration, Instant};
#[cfg(any(target_arch = "wasm32", test))]
use winit::dpi::PhysicalSize;

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn positive_f64(value: f64) -> Option<f64> {
    value.is_finite().then_some(value).filter(|value| *value > 0.0)
}

#[cfg(target_arch = "wasm32")]
pub(super) fn web_render_scale(window: &web_sys::Window, config: &PlayerSettings) -> f64 {
    let scale = web_render_scale_from_values(
        config.web_render_scale_mode,
        config.web_fixed_render_scale,
        config.web_max_render_scale,
        window.device_pixel_ratio(),
    );
    assert!(
        scale.is_finite() && scale > 0.0,
        "PlayerSettings web render scale must be a positive finite number"
    );
    scale
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn web_render_scale_from_values(
    mode: WebRenderScaleMode,
    fixed_scale: f64,
    max_scale: f64,
    device_pixel_ratio: f64,
) -> f64 {
    let dpr = device_pixel_ratio.max(1.0);
    match mode {
        WebRenderScaleMode::DevicePixelRatio => dpr,
        WebRenderScaleMode::Fixed => fixed_scale,
        WebRenderScaleMode::Capped => dpr.min(max_scale),
    }
}

/// Whether a window presenting in `mode` waits for the display's refresh,
/// which then paces the loop. Off and mailbox present without waiting.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn vsynced(mode: PresentMode) -> bool {
    matches!(mode, PresentMode::On | PresentMode::Adaptive)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn native_frame_interval(
    target_frame_rate: i32,
    vsync: bool,
    refresh_rate_millihertz: Option<u32>,
) -> Option<Duration> {
    if target_frame_rate > 0 {
        return Some(Duration::from_secs_f64(1.0 / target_frame_rate as f64));
    }
    if !vsync {
        return None;
    }

    let refresh_rate_millihertz = refresh_rate_millihertz
        .filter(|refresh_rate| *refresh_rate > 0)
        .unwrap_or(60_000);
    Some(Duration::from_secs_f64(1_000.0 / f64::from(refresh_rate_millihertz)))
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn native_frame_due(last_frame_start: Option<Instant>, now: Instant, interval: Option<Duration>) -> bool {
    let Some(interval) = interval else {
        return true;
    };
    let Some(last_frame_start) = last_frame_start else {
        return true;
    };
    now.duration_since(last_frame_start) >= interval
}

/// How a native loop with nothing to do sleeps: until the earliest timed
/// frame request falls due, or until the next event.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn idle_control_flow(now: Instant, timed_frame: Option<Duration>) -> winit::event_loop::ControlFlow {
    match timed_frame.and_then(|delay| now.checked_add(delay)) {
        Some(deadline) => winit::event_loop::ControlFlow::WaitUntil(deadline),
        None => winit::event_loop::ControlFlow::Wait,
    }
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn physical_canvas_extent(css_extent: f64, scale: f64) -> u32 {
    (css_extent * scale).round().clamp(1.0, u32::MAX as f64) as u32
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn physical_canvas_size(css_width: f64, css_height: f64, scale: f64) -> PhysicalSize<u32> {
    PhysicalSize::new(
        physical_canvas_extent(css_width, scale),
        physical_canvas_extent(css_height, scale),
    )
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn canvas_scale_factor_from_extents(
    css_width: Option<f64>,
    css_height: Option<f64>,
    backing_width: u32,
    backing_height: u32,
) -> Option<f64> {
    let width_scale = css_width
        .and_then(positive_f64)
        .map(|width| f64::from(backing_width.max(1)) / width);
    let height_scale = css_height
        .and_then(positive_f64)
        .map(|height| f64::from(backing_height.max(1)) / height);
    let scale = match (width_scale, height_scale) {
        (Some(width), Some(height)) => Some((width + height) * 0.5),
        (Some(width), None) => Some(width),
        (None, Some(height)) => Some(height),
        (None, None) => None,
    }?;
    (scale.is_finite() && scale > 0.0).then_some(scale)
}
