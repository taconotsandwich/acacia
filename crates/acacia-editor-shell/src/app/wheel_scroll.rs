//! Fixes dogfood finding X3: Slint 1.16's `ListView` is built on `Flickable`,
//! whose `handle_mouse_filter` (see i-slint-core's `items/flickable.rs`)
//! intercepts a `TouchPhase::Started` wheel event unconditionally and only
//! arms capture bookkeeping -- it never moves the viewport. A discrete/clicky
//! mouse-wheel notch (observed in a KWin virtual session, and on real
//! hardware without smooth-scroll support) arrives as exactly that: a lone
//! `Started` with no follow-up `Moved`, so it never scrolls. Touchpad/smooth
//! scrolling is unaffected: it generates real `Moved` events, which
//! `Flickable` already applies to the viewport.
//!
//! The fix lives at the window level, not in each list's Slint markup: a
//! `winit` window-event hook (`slint::winit_030::WinitWindowAccessor`)
//! normalizes a `Started` wheel tick with a nonzero delta into a synthetic
//! `slint::platform::WindowEvent::PointerScrolled` dispatch, and suppresses
//! Slint's own routing of the raw event. `try_dispatch_event` always resolves
//! `PointerScrolled` to `TouchPhase::Cancelled` internally (`i-slint-core`'s
//! `api.rs`) -- the same phase Flickable's own source comments say a
//! phase-agnostic backend (Qt) uses for every wheel tick -- and `Flickable`'s
//! `process_wheel_event` applies a `Cancelled` wheel exactly like a `Moved`
//! one, so the synthetic dispatch scrolls the list precisely once. Every
//! other phase (a genuine touchpad gesture's `Moved`/`Ended`, or a
//! zero-delta `Started` some platforms send to merely open a gesture) is
//! left untouched, since Slint's default routing already handles those
//! correctly.

use slint::winit_030::{winit, EventResult, WinitWindowAccessor};

/// A wheel-event phase, independent of the `winit` crate so
/// [`decide_wheel_action`] can be unit tested without a live winit window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WheelPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

/// What the window-event hook should do with an incoming wheel tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum WheelAction {
    /// Synthesize a `PointerScrolled` dispatch at `position` carrying
    /// `(delta_x, delta_y)`, and suppress Slint's own routing of the raw
    /// winit event.
    Dispatch {
        position: (f32, f32),
        delta_x: f32,
        delta_y: f32,
    },
    /// Let Slint's default winit routing handle the event unmodified.
    Propagate,
}

/// Pure decision function factored out of the winit hook so the phase
/// normalization can be tested headlessly: only a `Started` tick with a
/// nonzero delta and a known cursor position gets resynthesized. A
/// zero-delta `Started` (some platforms send one just to open a gesture) is
/// harmless either way -- Flickable's own `is_allowed_scroll_direction` check
/// ignores a zero delta on the scrollable axis -- so it is left alone rather
/// than dispatched needlessly. `Moved`/`Ended`/`Cancelled` are always left
/// alone: those already reach `Flickable` (and, for a real touchpad drag,
/// already move the viewport) through Slint's normal routing.
pub(super) fn decide_wheel_action(
    phase: WheelPhase,
    delta_x: f32,
    delta_y: f32,
    cursor: Option<(f32, f32)>,
) -> WheelAction {
    match (phase, cursor) {
        (WheelPhase::Started, Some(position)) if delta_x != 0.0 || delta_y != 0.0 => {
            WheelAction::Dispatch {
                position,
                delta_x,
                delta_y,
            }
        }
        _ => WheelAction::Propagate,
    }
}

/// Mirrors i-slint-backend-winit's own wheel-delta conversion
/// (`event_loop.rs`'s `WindowEvent::MouseWheel` arm) so a `Started` notch
/// resynthesized here scrolls by the same distance the backend would have
/// used for a `Moved` notch: 60 logical px per wheel line, or the OS pixel
/// delta converted to logical px for trackpad/precision-scroll deltas.
fn wheel_delta_to_logical_px(
    window: &slint::Window,
    delta: winit::event::MouseScrollDelta,
) -> (f32, f32) {
    match delta {
        winit::event::MouseScrollDelta::LineDelta(x, y) => (x * 60.0, y * 60.0),
        winit::event::MouseScrollDelta::PixelDelta(physical) => {
            let scale = window.scale_factor() as f64;
            let logical = physical.to_logical::<f64>(scale);
            (logical.x as f32, logical.y as f32)
        }
    }
}

/// Installs the wheel-scroll phase-normalization hook on `window`. Must be
/// called for every window that hosts a `ListView`: the main editor window,
/// each floating panel window, and (via its own copy in `acacia-launcher`,
/// which is a separate crate/binary) the launcher window.
pub(super) fn install_wheel_scroll_hook(window: &slint::Window) {
    let mut last_cursor: Option<(f32, f32)> = None;
    window.on_winit_window_event(move |window, event| match event {
        winit::event::WindowEvent::CursorMoved { position, .. } => {
            let scale = window.scale_factor() as f64;
            let logical = position.to_logical::<f64>(scale);
            last_cursor = Some((logical.x as f32, logical.y as f32));
            EventResult::Propagate
        }
        winit::event::WindowEvent::MouseWheel { delta, phase, .. } => {
            let (delta_x, delta_y) = wheel_delta_to_logical_px(window, *delta);
            let phase = match phase {
                winit::event::TouchPhase::Started => WheelPhase::Started,
                winit::event::TouchPhase::Moved => WheelPhase::Moved,
                winit::event::TouchPhase::Ended => WheelPhase::Ended,
                winit::event::TouchPhase::Cancelled => WheelPhase::Cancelled,
            };
            match decide_wheel_action(phase, delta_x, delta_y, last_cursor) {
                WheelAction::Dispatch {
                    position,
                    delta_x,
                    delta_y,
                } => {
                    window.dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                        position: slint::LogicalPosition::new(position.0, position.1),
                        delta_x,
                        delta_y,
                    });
                    EventResult::PreventDefault
                }
                WheelAction::Propagate => EventResult::Propagate,
            }
        }
        _ => EventResult::Propagate,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn started_with_nonzero_delta_and_known_cursor_dispatches() {
        let action = decide_wheel_action(WheelPhase::Started, 0.0, -60.0, Some((12.0, 34.0)));
        assert_eq!(
            action,
            WheelAction::Dispatch {
                position: (12.0, 34.0),
                delta_x: 0.0,
                delta_y: -60.0,
            }
        );
    }

    #[test]
    fn started_with_zero_delta_propagates() {
        assert_eq!(
            decide_wheel_action(WheelPhase::Started, 0.0, 0.0, Some((0.0, 0.0))),
            WheelAction::Propagate
        );
    }

    #[test]
    fn started_with_no_known_cursor_propagates() {
        // No CursorMoved has arrived yet for this window; without a position
        // there is nowhere to anchor a synthetic PointerScrolled, so let
        // Slint's default (no-op) routing handle it instead of guessing.
        assert_eq!(
            decide_wheel_action(WheelPhase::Started, 0.0, -60.0, None),
            WheelAction::Propagate
        );
    }

    #[test]
    fn moved_always_propagates() {
        // A genuine touchpad gesture's Moved events already reach Flickable
        // and move the viewport through Slint's normal routing.
        assert_eq!(
            decide_wheel_action(WheelPhase::Moved, 0.0, -12.0, Some((5.0, 5.0))),
            WheelAction::Propagate
        );
    }

    #[test]
    fn ended_always_propagates() {
        assert_eq!(
            decide_wheel_action(WheelPhase::Ended, 0.0, 0.0, Some((5.0, 5.0))),
            WheelAction::Propagate
        );
    }

    #[test]
    fn cancelled_always_propagates() {
        // Cancelled is already the phase-agnostic path Flickable itself
        // handles like a Moved tick (see the module doc comment); intercepting
        // it too would double-apply the same delta.
        assert_eq!(
            decide_wheel_action(WheelPhase::Cancelled, 0.0, -60.0, Some((5.0, 5.0))),
            WheelAction::Propagate
        );
    }
}
