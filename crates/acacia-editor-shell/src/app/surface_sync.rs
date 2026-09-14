use acacia_editor::session::EditorRefreshHint;
use acacia_editor::state::EditorPanelSnapshot;
use slint::{ComponentHandle, SharedString};

use crate::{dock, EditorBridge, GameViewContract, MainWindow, Tooltips};
use acacia_editor_host::thumbnails::ThumbnailCache;

use super::floating_windows::FloatingWindows;
use super::surface_projection::copy_panel_view_state;
use super::viewport_surfaces::sync_active_tool_surfaces;
use super::window_lifecycle::set_main_window_document_edited;
use acacia_editor_host::viewport_input::active_tool_index;

pub(super) fn sync_all_surfaces(
    window: &MainWindow,
    snapshot: &EditorPanelSnapshot,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
) {
    park_text_focus_before_target_change(window, snapshot, floating_windows);
    dock::sinks::sync_all(window, snapshot, thumbnails);
    sync_floating_view_state(window, floating_windows);
    floating_windows.for_each(|floating| {
        dock::sinks::sync_all(floating, snapshot, thumbnails);
    });
    sync_active_tool_surfaces(
        window,
        floating_windows,
        active_tool_index(&snapshot.active_tool),
    );
    set_main_window_document_edited(window, snapshot.is_world_dirty);
}

/// Blur any focused text field before a refresh swaps the inspector to a
/// different target. Same-length inspector refreshes reuse the row delegates in
/// place (see `set_inspector_rows_preserving`), so a field left focused across a
/// target swap keeps its typed text and `user-edited` flag while the row data —
/// and the bridge `inspector-target-id` that field commits resolve against —
/// move to the new target underneath it (live-found on browser-quest: an
/// asset's "axe" kind string offered to a node's Sort Layer). The park keeps
/// the swap from inheriting a live edit: the phantom caret disappears and the
/// root scope's `changed has-focus` clears the shared `text-input-focused`
/// gate, re-arming the menu shortcuts.
///
/// What the park can NOT do is direct where the in-flight edit goes: Slint runs
/// `changed has-focus` deferred in the event loop, so the field's blur callback
/// fires only AFTER this refresh has installed the new target — every live
/// property it reads names the new target by then. The blur commit is therefore
/// identity-stamped in the field widgets themselves (`commit-stamp` captured at
/// typing time, see FlatField in widgets.slint): a stale commit is dropped, so
/// a target swap discards an uncommitted edit rather than misdirecting it.
fn park_text_focus_before_target_change(
    window: &MainWindow,
    snapshot: &EditorPanelSnapshot,
    floating_windows: &FloatingWindows,
) {
    let bridge = window.global::<EditorBridge>();
    if !bridge.get_text_input_focused() {
        return;
    }
    if bridge.get_inspector_target_id().as_str() == snapshot.inspector_target_id
        && bridge.get_inspector_target_type().as_str() == snapshot.inspector_target_type
    {
        return;
    }
    // The focused field may live in any window (main or a floating panel), and
    // window focus is per-window in Slint: park them all so the owning window's
    // field blurs now. The non-owning windows just re-arm their shortcut roots.
    window.invoke_give_root_focus();
    floating_windows.for_each(|floating| {
        floating.invoke_give_root_focus();
    });
}

pub(super) fn sync_hints_surfaces(
    window: &MainWindow,
    snapshot: &EditorPanelSnapshot,
    hints: &[EditorRefreshHint],
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
) {
    if hints.iter().any(|hint| {
        matches!(
            hint,
            EditorRefreshHint::Inspector | EditorRefreshHint::Assets
        )
    }) {
        park_text_focus_before_target_change(window, snapshot, floating_windows);
    }
    dock::sinks::sync_hints(window, snapshot, hints, thumbnails);
    sync_floating_view_state(window, floating_windows);
    floating_windows.for_each(|floating| {
        dock::sinks::sync_hints(floating, snapshot, hints, thumbnails);
    });
    sync_active_tool_surfaces(
        window,
        floating_windows,
        active_tool_index(&snapshot.active_tool),
    );
    set_main_window_document_edited(window, snapshot.is_world_dirty);
}

pub(super) fn sync_hierarchies_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    snapshot: &EditorPanelSnapshot,
) {
    dock::sinks::sync_hierarchies(window, snapshot);
    sync_floating_view_state(window, floating_windows);
    floating_windows.for_each(|floating| {
        dock::sinks::sync_hierarchies(floating, snapshot);
    });
}

pub(super) fn sync_inspector_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    snapshot: &EditorPanelSnapshot,
) {
    dock::sinks::sync_inspector(window, snapshot);
    sync_floating_view_state(window, floating_windows);
    floating_windows.for_each(|floating| {
        dock::sinks::sync_inspector(floating, snapshot);
    });
}

pub(super) fn sync_console_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    snapshot: &EditorPanelSnapshot,
) {
    dock::sinks::sync_console(window, snapshot);
    sync_floating_view_state(window, floating_windows);
    floating_windows.for_each(|floating| {
        dock::sinks::sync_console(floating, snapshot);
    });
}

pub(super) fn sync_profiler_surfaces(
    window: &MainWindow,
    snapshot: &acacia_profiler::ProfilerSnapshot,
    follow_live: bool,
    enabled: bool,
    floating_windows: &FloatingWindows,
) {
    dock::sinks::sync_profiler(window, snapshot, follow_live, enabled);
    sync_floating_view_state(window, floating_windows);
    floating_windows.for_each(|floating| {
        dock::sinks::sync_profiler(floating, snapshot, follow_live, enabled);
    });
}

fn sync_floating_view_state(window: &MainWindow, floating_windows: &FloatingWindows) {
    floating_windows.for_each(|floating| {
        copy_panel_view_state(window, floating);
    });
}

/// Set the shared `text-input-focused` flag on the main window and every floating
/// panel window. The native macOS menu bar is per-OS-window, so the Edit menu's
/// `!text-input-focused` gates must agree across every window: a field focused in
/// any window (or the root scope reclaiming focus) drives every menu bar through
/// this one fan-out, so the flag never goes stale on a non-emitting window.
pub(super) fn set_text_input_focused_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    focused: bool,
) {
    window
        .global::<EditorBridge>()
        .set_text_input_focused(focused);
    floating_windows.for_each(|floating| {
        floating
            .global::<EditorBridge>()
            .set_text_input_focused(focused);
    });
}

/// Clear the panel-tab drag state on the main window and every floating panel.
/// The drag globals live on the bridge so the avatar/preview overlay (in
/// MainWindow) and the per-window tab tooltips read one source of truth; resetting
/// every surface keeps a drag started in a floating window from leaving a stale
/// active flag behind. The hovered leaf/zone reset to -1 so a re-armed drag starts
/// with no spurious preview.
pub(super) fn clear_panel_drag(window: &MainWindow, floating_windows: &FloatingWindows) {
    let reset_drag = |bridge: &EditorBridge<'_>| {
        bridge.set_panel_drag_active(false);
        bridge.set_panel_drag_panel_id(SharedString::new());
        bridge.set_panel_drag_title(SharedString::new());
        bridge.set_panel_drag_hovered_leaf(-1);
        bridge.set_panel_drag_hovered_zone(-1);
    };
    let reset_tooltip = |tooltips: &Tooltips<'_>| {
        // A panel-tab drag that ends in a float destroys the claiming tab's
        // TooltipBubble mid-hover (the leaf it lived in is torn down), so its
        // `changed shown` hide transition never fires and "Drag to dock <Panel>"
        // is painted forever wherever the pointer lands (finding E19, whose N3
        // upgrade found it occluding the live Game View during Play). Every
        // drag -- dock, float, or cancel -- funnels through this one reset, so
        // clearing the shared tooltip claim here covers all of them. Clearing
        // the TEXT alone is not enough: the dying bubble still holds the
        // current claim and its `shown` never flips, so its 150ms refresh
        // timer re-publishes the text right after this reset and THEN the tab
        // dies (observed live re-floating the solo Inspector tab). Bumping the
        // claim counter invalidates the claim, which stops that timer
        // (`running` requires holding the current claim) before it can fire.
        tooltips.set_tooltip_claim(tooltips.get_tooltip_claim() + 1);
        tooltips.set_tooltip_text(SharedString::new());
        tooltips.set_tooltip_x(0.0);
        tooltips.set_tooltip_y(0.0);
    };
    reset_drag(&window.global::<EditorBridge>());
    reset_tooltip(&window.global::<Tooltips>());
    floating_windows.for_each(|floating| {
        reset_drag(&floating.global::<EditorBridge>());
        reset_tooltip(&floating.global::<Tooltips>());
    });
}

/// Mirror the background-build flag onto the main window and every floating panel
/// so the Build Scripts entry points and the Play button gate consistently
/// wherever the File menu / toolbar is shown.
pub(super) fn set_is_building_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    building: bool,
) {
    window.global::<EditorBridge>().set_is_building(building);
    floating_windows.for_each(|floating| {
        floating.global::<EditorBridge>().set_is_building(building);
    });
}

/// Mirror an inspector field commit's error state (or its clearing) onto the
/// main window and every floating panel, so a field's error border/tooltip
/// shows wherever that row is displayed. `stamp` is the failing row's
/// `row-stamp` identity ("" clears the error); `message` is the human-readable
/// text shown in the field's tooltip.
pub(super) fn set_inspector_field_error_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    stamp: &str,
    message: &str,
) {
    let stamp = SharedString::from(stamp);
    let message = SharedString::from(message);
    let set = |bridge: &EditorBridge<'_>| {
        bridge.set_inspector_field_error_stamp(stamp.clone());
        bridge.set_inspector_field_error_message(message.clone());
    };
    set(&window.global::<EditorBridge>());
    floating_windows.for_each(|floating| {
        set(&floating.global::<EditorBridge>());
    });
}

pub(super) fn sync_game_view_camera_status_surfaces(
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    status: String,
) {
    let status = SharedString::from(status);
    window
        .global::<GameViewContract>()
        .set_game_view_camera_status(status.clone());
    floating_windows.for_each(|floating| {
        floating
            .global::<GameViewContract>()
            .set_game_view_camera_status(status.clone());
    });
}
