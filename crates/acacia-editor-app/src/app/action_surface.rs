use slint::{ComponentHandle, LogicalPosition, PhysicalPosition};

use crate::{FloatingPanelWindow, MainWindow};

/// Which window class an action installer is currently wiring.
#[derive(Clone, Copy)]
enum SurfaceTarget<'a> {
    Main,
    Floating(&'a FloatingPanelWindow),
}

/// The window an action installer installs its callbacks on.
///
/// Slint globals are per-component-instance, so `EditorActions`/`EditorBridge`
/// on a floating panel window are a different callback set from MAIN's: an
/// installer that only ever wrote to MAIN left every floated panel's buttons
/// unconnected. Every `wire_*` installer therefore takes a surface instead of a
/// bare `&MainWindow` and runs once per window, while the closures it installs
/// keep operating on MAIN (the single owner of the dock, the session commands,
/// and the native dialogs' parent) exactly as before. The handful of callbacks
/// that must act on their OWN window take a [`SurfaceHandle`] instead.
#[derive(Clone, Copy)]
pub(super) struct ActionSurface<'a> {
    main: &'a MainWindow,
    target: SurfaceTarget<'a>,
}

impl<'a> ActionSurface<'a> {
    pub(super) fn main(window: &'a MainWindow) -> Self {
        Self {
            main: window,
            target: SurfaceTarget::Main,
        }
    }

    pub(super) fn floating(floating: &'a FloatingPanelWindow, main: &'a MainWindow) -> Self {
        Self {
            main,
            target: SurfaceTarget::Floating(floating),
        }
    }

    /// The main window every installed closure commands against.
    pub(super) fn main_window(&self) -> &'a MainWindow {
        self.main
    }

    pub(super) fn native_window(&self) -> &slint::Window {
        match self.target {
            SurfaceTarget::Main => self.main.window(),
            SurfaceTarget::Floating(window) => window.window(),
        }
    }

    /// The global instance to install callbacks on for this window.
    pub(super) fn global<T>(&self) -> T
    where
        T: slint::Global<'a, MainWindow> + slint::Global<'a, FloatingPanelWindow>,
    {
        match self.target {
            SurfaceTarget::Main => self.main.global::<T>(),
            SurfaceTarget::Floating(floating) => floating.global::<T>(),
        }
    }

    /// A `'static` handle to this window, for callbacks that act on the window
    /// that fired them rather than on MAIN.
    pub(super) fn window_id(&self) -> acacia_editor::dock::controller::DockWindow {
        match self.target {
            SurfaceTarget::Main => acacia_editor::dock::controller::DockWindow::Main,
            SurfaceTarget::Floating(floating) => {
                acacia_editor::dock::controller::DockWindow::Floating(
                    floating.get_panel_id().to_string(),
                )
            }
        }
    }

    pub(super) fn handle(&self) -> SurfaceHandle {
        match self.target {
            SurfaceTarget::Main => SurfaceHandle::Main(self.main.as_weak()),
            SurfaceTarget::Floating(floating) => SurfaceHandle::Floating(floating.as_weak()),
        }
    }
}

/// A cloneable, `'static` reference to the window an installer wired.
#[derive(Clone)]
pub(super) enum SurfaceHandle {
    Main(slint::Weak<MainWindow>),
    Floating(slint::Weak<FloatingPanelWindow>),
}

impl SurfaceHandle {
    pub(super) fn viewport_point_to_buffer(
        &self,
        size: (u32, u32),
        x: f32,
        y: f32,
    ) -> Option<(f32, f32)> {
        let map = |viewport: crate::ViewportContract<'_>, scale| {
            acacia_editor_host::game_view_metrics::panel_point_to_buffer_px(
                viewport.get_viewport_px_width(),
                viewport.get_viewport_px_height(),
                scale,
                size.0,
                size.1,
                x,
                y,
            )
        };
        match self {
            Self::Main(weak) => weak.upgrade().map(|window| {
                map(
                    window.global::<crate::ViewportContract>(),
                    window.window().scale_factor(),
                )
            }),
            Self::Floating(weak) => weak.upgrade().map(|window| {
                map(
                    window.global::<crate::ViewportContract>(),
                    window.window().scale_factor(),
                )
            }),
        }
    }

    pub(super) fn set_window_focused(&self, focused: bool) {
        match self {
            Self::Main(weak) => {
                if let Some(window) = weak.upgrade() {
                    window
                        .global::<crate::EditorBridge>()
                        .set_window_focused(focused);
                }
            }
            Self::Floating(weak) => {
                if let Some(window) = weak.upgrade() {
                    window
                        .global::<crate::EditorBridge>()
                        .set_window_focused(focused);
                }
            }
        }
    }

    #[cfg(feature = "editor-package-acacia-graph")]
    pub(super) fn graph_viewport_size(&self) -> Option<[f32; 2]> {
        let size = |bridge: crate::EditorBridge<'_>| {
            [bridge.get_graph_px_width(), bridge.get_graph_px_height()]
        };
        match self {
            Self::Main(weak) => weak
                .upgrade()
                .map(|window| size(window.global::<crate::EditorBridge>())),
            Self::Floating(weak) => weak
                .upgrade()
                .map(|window| size(window.global::<crate::EditorBridge>())),
        }
    }

    #[cfg(feature = "editor-package-acacia-graph")]
    pub(super) fn with_graph<T>(&self, f: impl FnOnce(crate::GraphContract<'_>) -> T) -> Option<T> {
        match self {
            Self::Main(weak) => weak
                .upgrade()
                .map(|window| f(window.global::<crate::GraphContract>())),
            Self::Floating(weak) => weak
                .upgrade()
                .map(|window| f(window.global::<crate::GraphContract>())),
        }
    }

    pub(super) fn clear_tree_drag(&self) {
        match self {
            Self::Main(weak) => {
                if let Some(window) = weak.upgrade() {
                    window
                        .global::<crate::WorldHierarchyContract>()
                        .set_world_hierarchy_drag_active(false);
                    window
                        .global::<crate::WorldHierarchyContract>()
                        .set_pointer_gesture(Default::default());
                    window
                        .global::<crate::AssetStructureContract>()
                        .set_ui_element_drag_active(false);
                    window
                        .global::<crate::AssetStructureContract>()
                        .set_pointer_gesture(Default::default());
                }
            }
            Self::Floating(weak) => {
                if let Some(window) = weak.upgrade() {
                    window
                        .global::<crate::WorldHierarchyContract>()
                        .set_world_hierarchy_drag_active(false);
                    window
                        .global::<crate::WorldHierarchyContract>()
                        .set_pointer_gesture(Default::default());
                    window
                        .global::<crate::AssetStructureContract>()
                        .set_ui_element_drag_active(false);
                    window
                        .global::<crate::AssetStructureContract>()
                        .set_pointer_gesture(Default::default());
                }
            }
        }
    }

    /// Focus this window's own root `FocusScope`. Popup search fields call it
    /// before `show()` so Slint captures the root scope as the popup's
    /// focus-item-in-parent, and every close path restores focus here; a
    /// floating window has to re-arm its own root, not MAIN's.
    pub(super) fn give_root_focus(&self) {
        match self {
            Self::Main(weak) => {
                if let Some(window) = weak.upgrade() {
                    window.invoke_give_root_focus();
                }
            }
            Self::Floating(weak) => {
                if let Some(floating) = weak.upgrade() {
                    floating.invoke_give_root_focus();
                }
            }
        }
    }

    /// Convert a point reported in this window's own logical pixels into MAIN's
    /// window-relative space. MAIN's drop-zone hit-test (`DockState::leaf_at`
    /// via `window_to_area`) expects coordinates relative to MAIN's own client
    /// area, so a drag-back gesture armed inside a floating window has to be
    /// converted before it reaches the shared dock state. Points from MAIN are
    /// already in that space and pass through unchanged.
    pub(super) fn point_to_main_window(&self, main: &MainWindow, x: f32, y: f32) -> (f32, f32) {
        match self {
            Self::Main(_) => (x, y),
            Self::Floating(weak) => match weak.upgrade() {
                Some(floating) => floating_point_to_main_window(&floating, main, x, y),
                None => (x, y),
            },
        }
    }
}

fn floating_point_to_main_window(
    floating: &FloatingPanelWindow,
    main: &MainWindow,
    x: f32,
    y: f32,
) -> (f32, f32) {
    translate_floating_point(
        floating.window().position(),
        main.window().position(),
        floating.window().scale_factor(),
        main.window().scale_factor(),
        x,
        y,
    )
}

/// Pure core of [`floating_point_to_main_window`], factored out so the mixed-DPI
/// arithmetic is unit-testable without a live pair of Slint windows.
///
/// `floating_pos`/`main_pos` are the two windows' physical screen positions;
/// `floating_scale`/`main_scale` are their respective DPI scale factors; `(x,
/// y)` is the point in FLOATING's own logical pixels. Let `Pf`, `Pm` be the
/// physical positions and `fs`, `ms` the scale factors: the point in MAIN's
/// logical space is `(Pf - Pm) / ms + (x, y) * (fs / ms)`. The two window
/// origins are physical values, so they always convert with MAIN's scale; the
/// incoming point, however, is already in FLOATING's logical space, so at
/// mismatched DPI it must first be rescaled by the ratio of the two scale
/// factors (not converted with either origin's own scale, which would mix
/// logical coordinate spaces) before it can be added to the MAIN-logical
/// origin diff. With `fs == ms` this reduces exactly to the origin diff plus
/// the raw point.
fn translate_floating_point(
    floating_pos: PhysicalPosition,
    main_pos: PhysicalPosition,
    floating_scale: f32,
    main_scale: f32,
    x: f32,
    y: f32,
) -> (f32, f32) {
    let floating_origin = LogicalPosition::from_physical(floating_pos, main_scale);
    let main_origin = LogicalPosition::from_physical(main_pos, main_scale);
    let ratio = floating_scale / main_scale;
    (
        floating_origin.x - main_origin.x + x * ratio,
        floating_origin.y - main_origin.y + y * ratio,
    )
}

#[cfg(test)]
#[path = "../tests/app/action_surface/mod.rs"]
mod tests;
