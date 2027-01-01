//! What a window's screen draws over it and how the screen is turned: the
//! safe area, the display cutouts, the orientation, and the orientations the
//! screen may turn to.
//!
//! A phone's platform reports the first three and holds the screen to the
//! last. A desktop and a page report nothing, so a window keeps the values a
//! screen that draws over nothing has, and asking either for a set of
//! orientations changes nothing and logs one warning. Every change a window's
//! state takes is one `WindowEventKind::ScreenChanged`.

use std::collections::BTreeMap;

use acacia_core::Rect;
use acacia_core::WindowId as AcaciaWindowId;
use acacia_window::{ScreenOrientation, ScreenOrientations, WindowEventKind, WindowSafeArea, Windows};
use winit::window::Window;

use super::AcaciaApp;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "ios")]
mod ios;

#[cfg(target_os = "android")]
pub(super) use android::ActivityScreen;

/// What a platform says about the screen under one window, in the window's
/// physical pixels from its top left corner.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct ScreenReport {
    pub safe_area: WindowSafeArea,
    pub cutouts: Vec<Rect>,
    /// How the screen is turned; `None` where the platform does not say.
    pub orientation: Option<ScreenOrientation>,
}

pub(super) trait ScreenBackend {
    /// The screen under `window` now; `None` when the platform has nothing
    /// to say, which leaves the window's state as it is.
    fn report(&mut self, window: Option<&Window>) -> Option<ScreenReport>;

    /// Hold the screen to `allowed` and answer the set the platform holds it
    /// to, which a platform with fewer choices rounds; `None` where the
    /// platform cannot hold a screen.
    fn hold(&mut self, window: Option<&Window>, allowed: ScreenOrientations) -> Option<ScreenOrientations>;
}

/// The orientation sets windows asked for. One asked for before its native
/// window exists is kept and applied when the window is created.
pub(super) struct ScreenTracker {
    backend: Box<dyn ScreenBackend>,
    requested: BTreeMap<AcaciaWindowId, ScreenOrientations>,
    warned_cannot_hold: bool,
}

impl Default for ScreenTracker {
    fn default() -> Self {
        Self::with_backend(PlatformScreen)
    }
}

impl ScreenTracker {
    pub(super) fn with_backend(backend: impl ScreenBackend + 'static) -> Self {
        Self {
            backend: Box::new(backend),
            requested: BTreeMap::new(),
            warned_cannot_hold: false,
        }
    }

    fn hold(&mut self, id: AcaciaWindowId, window: Option<&Window>, allowed: ScreenOrientations) -> ScreenOrientations {
        if let Some(applied) = self.backend.hold(window, allowed) {
            return applied;
        }
        if !self.warned_cannot_hold {
            self.warned_cannot_hold = true;
            tracing::warn!(
                window = id.value(),
                "allowed orientations cannot be applied on this platform; the screen turns as the platform decides"
            );
        }
        ScreenOrientations::ALL
    }

    /// Record the set `id` asked for and, when its native window exists,
    /// apply it. The applied set, or `None` while the request waits for the
    /// window.
    pub(super) fn request(
        &mut self,
        id: AcaciaWindowId,
        allowed: ScreenOrientations,
        window_exists: bool,
        window: Option<&Window>,
    ) -> Option<ScreenOrientations> {
        self.requested.insert(id, allowed);
        window_exists.then(|| self.hold(id, window, allowed))
    }

    /// Apply the set `id` asked for before its native window existed. The
    /// applied set, or `None` when the window asked for none.
    pub(super) fn on_window_created(
        &mut self,
        id: AcaciaWindowId,
        window: Option<&Window>,
    ) -> Option<ScreenOrientations> {
        let allowed = self.requested.get(&id).copied()?;
        Some(self.hold(id, window, allowed))
    }

    /// Drop what a closing window asked for.
    pub(super) fn forget(&mut self, id: AcaciaWindowId) {
        self.requested.remove(&id);
    }
}

impl AcaciaApp {
    /// Carry out `WindowCommand::SetAllowedOrientations`.
    pub(super) fn apply_allowed_orientations_command(&mut self, id: AcaciaWindowId, allowed: ScreenOrientations) {
        let window = self.windows.get(&id).cloned();
        let applied = self.screen.request(id, allowed, window.is_some(), window.as_deref());
        if applied.is_some() {
            self.sync_window_screen(id, applied);
        }
    }

    /// Apply the orientations `id` asked for before its native window
    /// existed, and read the screen the new window is on.
    pub(super) fn apply_created_window_screen(&mut self, id: AcaciaWindowId) {
        let window = self.windows.get(&id).cloned();
        let applied = self.screen.on_window_created(id, window.as_deref());
        self.sync_window_screen(id, applied);
    }

    /// Read the screen under `id` again. A resize, a new scale and a redraw
    /// are when a platform has turned the screen or moved what it draws over
    /// the window.
    pub(super) fn refresh_window_screen(&mut self, id: AcaciaWindowId) {
        self.sync_window_screen(id, None);
    }

    /// Bring `id`'s state up to what the platform reports and to `applied`,
    /// the allowed orientations it now holds. A state that changes reports
    /// one `ScreenChanged`, whatever number of its values changed.
    fn sync_window_screen(&mut self, id: AcaciaWindowId, applied: Option<ScreenOrientations>) {
        let window = self.windows.get(&id).cloned();
        let report = self.screen.backend.report(window.as_deref());
        let (allowed, unchanged) = {
            let windows = self.app.world.get_resource::<Windows>();
            let Some(state) = windows.as_deref().and_then(|windows| windows.get(id)) else {
                return;
            };
            let allowed = applied.unwrap_or(state.allowed_orientations);
            let unchanged = allowed == state.allowed_orientations
                && report.as_ref().is_none_or(|report| {
                    *report
                        == ScreenReport {
                            safe_area: state.safe_area,
                            cutouts: state.display_cutouts.clone(),
                            orientation: state.reported_orientation,
                        }
                });
            (allowed, unchanged)
        };
        if unchanged {
            return;
        }
        self.update_window_state(id, |state| {
            state.allowed_orientations = allowed;
            if let Some(report) = &report {
                state.safe_area = report.safe_area;
                state.display_cutouts.clone_from(&report.cutouts);
                state.reported_orientation = report.orientation;
            }
        });
        self.push_window_event(id, WindowEventKind::ScreenChanged);
    }
}

/// A desktop's and a page's screen: it draws over no part of a window, says
/// nothing of how it is turned, and cannot be held.
#[cfg(not(target_os = "ios"))]
pub(super) struct PlatformScreen;

#[cfg(not(target_os = "ios"))]
impl ScreenBackend for PlatformScreen {
    fn report(&mut self, _window: Option<&Window>) -> Option<ScreenReport> {
        None
    }

    fn hold(&mut self, _window: Option<&Window>, _allowed: ScreenOrientations) -> Option<ScreenOrientations> {
        None
    }
}

#[cfg(target_os = "ios")]
pub(super) use ios::PlatformScreen;

/// Insets an Android window reports as `[left, top, right, bottom]` in
/// pixels. A negative inset is none.
#[cfg(any(target_os = "android", test))]
pub(super) fn android_safe_area(edges: [i32; 4]) -> WindowSafeArea {
    let [left, top, right, bottom] = edges.map(|edge| edge.max(0) as f32);
    WindowSafeArea {
        top,
        right,
        bottom,
        left,
    }
}

/// The larger of two insets on each edge: before Android 11 the system bars
/// and the cutout are asked for apart, and the safe area clears both.
#[cfg(any(target_os = "android", test))]
pub(super) fn larger_edges(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    std::array::from_fn(|edge| a[edge].max(b[edge]))
}

/// One `android.graphics.Rect` of a display cutout, given as
/// `[left, top, right, bottom]`; `None` for the empty rectangle Android lists
/// for an edge that has no cutout.
#[cfg(any(target_os = "android", test))]
pub(super) fn android_cutout(edges: [i32; 4]) -> Option<Rect> {
    let [left, top, right, bottom] = edges;
    (right > left && bottom > top)
        .then(|| Rect::new(left as f32, top as f32, (right - left) as f32, (bottom - top) as f32))
}

/// How an Android screen is turned. `rotation` is `Display.getRotation()`,
/// quarter turns from the device's natural orientation, and `width` and
/// `height` are the window's size at that rotation, which says whether the
/// natural orientation is a landscape one. A phone, portrait by nature, is
/// `LandscapeLeft` at one quarter turn; a tablet that is landscape by nature
/// is `LandscapeLeft` at none and goes through the same turns from there.
/// `None` for a rotation Android does not define.
#[cfg(any(target_os = "android", test))]
pub(super) fn android_orientation(rotation: i32, width: i32, height: i32) -> Option<ScreenOrientation> {
    const FROM_PORTRAIT: [ScreenOrientation; 4] = [
        ScreenOrientation::Portrait,
        ScreenOrientation::LandscapeLeft,
        ScreenOrientation::PortraitUpsideDown,
        ScreenOrientation::LandscapeRight,
    ];
    let quarter = usize::try_from(rotation).ok().filter(|quarter| *quarter < 4)?;
    let sideways = quarter % 2 == 1;
    let natural_landscape = (width > height) != sideways;
    Some(FROM_PORTRAIT[(quarter + usize::from(natural_landscape)) % 4])
}

/// The `ActivityInfo.SCREEN_ORIENTATION_*` value that holds an Android screen
/// to `allowed`, and the set that value allows. Android has a value for each
/// single orientation, for the two portraits and for the two landscapes; any
/// other set takes `USER`, which leaves out the upside-down portrait, or
/// `FULL_USER` when the set holds it.
#[cfg(any(target_os = "android", test))]
pub(super) fn android_requested_orientation(allowed: ScreenOrientations) -> (i32, ScreenOrientations) {
    const LANDSCAPE: i32 = 0;
    const PORTRAIT: i32 = 1;
    const USER: i32 = 2;
    const REVERSE_LANDSCAPE: i32 = 8;
    const REVERSE_PORTRAIT: i32 = 9;
    const USER_LANDSCAPE: i32 = 11;
    const USER_PORTRAIT: i32 = 12;
    const FULL_USER: i32 = 13;

    let portraits = ScreenOrientations::PORTRAIT | ScreenOrientations::PORTRAIT_UPSIDE_DOWN;
    let landscapes = ScreenOrientations::LANDSCAPE_LEFT | ScreenOrientations::LANDSCAPE_RIGHT;
    let exact = [
        (ScreenOrientations::PORTRAIT, PORTRAIT),
        (ScreenOrientations::PORTRAIT_UPSIDE_DOWN, REVERSE_PORTRAIT),
        (ScreenOrientations::LANDSCAPE_LEFT, LANDSCAPE),
        (ScreenOrientations::LANDSCAPE_RIGHT, REVERSE_LANDSCAPE),
        (portraits, USER_PORTRAIT),
        (landscapes, USER_LANDSCAPE),
    ];
    if let Some((set, value)) = exact.into_iter().find(|(set, _)| *set == allowed) {
        return (value, set);
    }
    if allowed.contains(ScreenOrientations::PORTRAIT_UPSIDE_DOWN) {
        (FULL_USER, ScreenOrientations::ALL)
    } else {
        (USER, ScreenOrientations::PORTRAIT | landscapes)
    }
}

/// The three sets of orientations an iOS window can be held to.
#[cfg(any(target_os = "ios", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum IosOrientationLock {
    LandscapeAndPortrait,
    Landscape,
    Portrait,
}

/// The lock that holds an iOS screen to `allowed`, and the set that lock
/// allows: the smallest of the three that has every orientation asked for,
/// or the portrait one for a set of portraits alone. An iPhone never turns
/// upside down, so its locks leave that orientation out; an iPad's hold it.
#[cfg(any(target_os = "ios", test))]
pub(super) fn ios_orientation_lock(allowed: ScreenOrientations, pad: bool) -> (IosOrientationLock, ScreenOrientations) {
    let landscapes = ScreenOrientations::LANDSCAPE_LEFT | ScreenOrientations::LANDSCAPE_RIGHT;
    let portraits = if pad {
        ScreenOrientations::PORTRAIT | ScreenOrientations::PORTRAIT_UPSIDE_DOWN
    } else {
        ScreenOrientations::PORTRAIT
    };
    let landscape = allowed.bits() & landscapes.bits() != 0;
    let portrait = allowed.bits() & !landscapes.bits() != 0;
    match (portrait, landscape) {
        (true, true) => (IosOrientationLock::LandscapeAndPortrait, portraits | landscapes),
        (false, true) => (IosOrientationLock::Landscape, landscapes),
        _ => (IosOrientationLock::Portrait, portraits),
    }
}

/// How an iOS screen is turned, from a `UIInterfaceOrientation`. UIKit names
/// a landscape after the side the home indicator is on, the opposite of the
/// side the device's top edge points to, so its "landscape right" is
/// `LandscapeLeft`. `None` for the unknown orientation.
#[cfg(any(target_os = "ios", test))]
pub(super) fn ios_orientation(interface_orientation: isize) -> Option<ScreenOrientation> {
    match interface_orientation {
        1 => Some(ScreenOrientation::Portrait),
        2 => Some(ScreenOrientation::PortraitUpsideDown),
        3 => Some(ScreenOrientation::LandscapeLeft),
        4 => Some(ScreenOrientation::LandscapeRight),
        _ => None,
    }
}

/// A view's `safeAreaInsets`, which UIKit states in points, in the physical
/// pixels of a view drawn at `scale` pixels a point.
#[cfg(any(target_os = "ios", test))]
pub(super) fn ios_safe_area(top: f64, left: f64, bottom: f64, right: f64, scale: f64) -> WindowSafeArea {
    let pixels = |points: f64| (points * scale).max(0.0) as f32;
    WindowSafeArea {
        top: pixels(top),
        right: pixels(right),
        bottom: pixels(bottom),
        left: pixels(left),
    }
}

#[cfg(test)]
#[path = "../tests/event_loop/screen.rs"]
mod tests;
