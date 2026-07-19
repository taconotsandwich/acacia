use acacia_editor::service::EditorRefreshHint;
use acacia_editor::state::EditorPanelSnapshot;
use slint::{ComponentHandle, SharedString};

use crate::{dock, EditorBridge, FloatingPanelWindow, MainWindow, Tooltips};

use super::dock_floating::for_each_floating_window;
use super::window_lifecycle::set_main_window_document_edited;
use super::THUMBS;

pub(super) fn sync_all_surfaces(window: &MainWindow, snapshot: &EditorPanelSnapshot) {
    park_text_focus_before_target_change(window, snapshot);
    THUMBS.with(|thumbs| {
        dock::sinks::sync_all(window, snapshot, thumbs);
        sync_floating_view_state(window);
        for_each_floating_window(|floating| {
            dock::sinks::sync_all(floating, snapshot, thumbs);
        });
    });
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
fn park_text_focus_before_target_change(window: &MainWindow, snapshot: &EditorPanelSnapshot) {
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
    for_each_floating_window(|floating| {
        floating.invoke_give_root_focus();
    });
}

pub(super) fn sync_hints_surfaces(
    window: &MainWindow,
    snapshot: &EditorPanelSnapshot,
    hints: &[EditorRefreshHint],
) {
    if hints.iter().any(|hint| {
        matches!(
            hint,
            EditorRefreshHint::Inspector | EditorRefreshHint::Assets
        )
    }) {
        park_text_focus_before_target_change(window, snapshot);
    }
    THUMBS.with(|thumbs| {
        dock::sinks::sync_hints(window, snapshot, hints, thumbs);
        sync_floating_view_state(window);
        for_each_floating_window(|floating| {
            dock::sinks::sync_hints(floating, snapshot, hints, thumbs);
        });
    });
    set_main_window_document_edited(window, snapshot.is_world_dirty);
}

pub(super) fn sync_hierarchies_surfaces(window: &MainWindow, snapshot: &EditorPanelSnapshot) {
    dock::sinks::sync_hierarchies(window, snapshot);
    sync_floating_view_state(window);
    for_each_floating_window(|floating| {
        dock::sinks::sync_hierarchies(floating, snapshot);
    });
}

pub(super) fn sync_inspector_surfaces(window: &MainWindow, snapshot: &EditorPanelSnapshot) {
    dock::sinks::sync_inspector(window, snapshot);
    sync_floating_view_state(window);
    for_each_floating_window(|floating| {
        dock::sinks::sync_inspector(floating, snapshot);
    });
}

pub(super) fn sync_profiler_surfaces(
    window: &MainWindow,
    snapshot: &acacia_profiler::ProfilerSnapshot,
    follow_live: bool,
    enabled: bool,
) {
    dock::sinks::sync_profiler(window, snapshot, follow_live, enabled);
    sync_floating_view_state(window);
    for_each_floating_window(|floating| {
        dock::sinks::sync_profiler(floating, snapshot, follow_live, enabled);
    });
}

fn sync_floating_view_state(window: &MainWindow) {
    let source = window.global::<EditorBridge>();
    for_each_floating_window(|floating| {
        let target = floating.global::<EditorBridge>();
        copy_bridge_view_state(&source, &target);
    });
}

pub(super) fn copy_bridge_view_state(source: &EditorBridge<'_>, target: &EditorBridge<'_>) {
    target.set_world_hierarchy_filter(source.get_world_hierarchy_filter());
    target.set_world_hierarchy_collapsed(source.get_world_hierarchy_collapsed());
    // The multi-selection set is service-authoritative (snapshot.selected-node-ids);
    // floating windows rebuild their rows from that same snapshot via their sinks,
    // so there is no bridge selection property to mirror here.
    target.set_world_hierarchy_anchor_id(source.get_world_hierarchy_anchor_id());
    target.set_world_hierarchy_drag_active(source.get_world_hierarchy_drag_active());
    target.set_world_hierarchy_drag_source_id(source.get_world_hierarchy_drag_source_id());
    target.set_world_hierarchy_drag_source_index(source.get_world_hierarchy_drag_source_index());
    target.set_world_hierarchy_drag_target_index(source.get_world_hierarchy_drag_target_index());
    target.set_world_hierarchy_drag_zone(source.get_world_hierarchy_drag_zone());
    target.set_asset_structure_filter(source.get_asset_structure_filter());
    target.set_asset_structure_collapsed(source.get_asset_structure_collapsed());
    target.set_asset_structure_selected_asset_id(source.get_asset_structure_selected_asset_id());
    target.set_asset_structure_selected_id(source.get_asset_structure_selected_id());
    target.set_asset_structure_authorable(source.get_asset_structure_authorable());
    target.set_viewport_context_kind(source.get_viewport_context_kind());
    target.set_viewport_context_label(source.get_viewport_context_label());
    target.set_viewport_context_detail(source.get_viewport_context_detail());
    target.set_viewport_context_message(source.get_viewport_context_message());
    target.set_viewport_context_has_preview(source.get_viewport_context_has_preview());
    target.set_viewport_view_mode(source.get_viewport_view_mode());
    target.set_navigation_overlay_visible(source.get_navigation_overlay_visible());
    target.set_asset_preview_label(source.get_asset_preview_label());
    target.set_asset_preview_detail(source.get_asset_preview_detail());
    target.set_asset_preview_message(source.get_asset_preview_message());
    target.set_asset_preview_has_preview(source.get_asset_preview_has_preview());
    target.set_asset_preview_ui_document(source.get_asset_preview_ui_document());
    target.set_asset_preview_ui_mode(source.get_asset_preview_ui_mode());
    target.set_asset_preview_frame(source.get_asset_preview_frame());
    target.set_asset_preview_overlay_frame(source.get_asset_preview_overlay_frame());
    target.set_graph_has_document(source.get_graph_has_document());
    target.set_graph_asset_name(source.get_graph_asset_name());
    target.set_graph_domain_label(source.get_graph_domain_label());
    target.set_graph_status_label(source.get_graph_status_label());
    target.set_graph_diagnostic_label(source.get_graph_diagnostic_label());
    target.set_graph_surface_width(source.get_graph_surface_width());
    target.set_graph_surface_height(source.get_graph_surface_height());
    target.set_graph_origin_x(source.get_graph_origin_x());
    target.set_graph_origin_y(source.get_graph_origin_y());
    target.set_graph_node_rows(source.get_graph_node_rows());
    target.set_graph_port_rows(source.get_graph_port_rows());
    target.set_graph_wire_rows(source.get_graph_wire_rows());
    target.set_graph_group_rows(source.get_graph_group_rows());
    target.set_graph_note_rows(source.get_graph_note_rows());
    target.set_graph_property_rows(source.get_graph_property_rows());
    target.set_graph_create_rows(source.get_graph_create_rows());
    target.set_graph_pan_x(source.get_graph_pan_x());
    target.set_graph_pan_y(source.get_graph_pan_y());
    target.set_graph_zoom(source.get_graph_zoom());
    // Minimap content bounds are pushed on the main bridge during the graph sync
    // (from graph_bounds); mirror them so a floating window's minimap fits the
    // same region as the main window's.
    target.set_graph_content_x(source.get_graph_content_x());
    target.set_graph_content_y(source.get_graph_content_y());
    target.set_graph_content_width(source.get_graph_content_width());
    target.set_graph_content_height(source.get_graph_content_height());
    target.set_graph_pending_port_id(source.get_graph_pending_port_id());
    // The snap toggle is a persistent view setting, so mirror it. The transient
    // preview props (snap-authored x/y + guide rows) are per-drag and per-window,
    // like the hover props, so they are deliberately NOT mirrored.
    target.set_graph_snap_enabled(source.get_graph_snap_enabled());
    // The minimap visibility toggle is a persistent view setting, so mirror it
    // main->floating exactly like the snap toggle.
    target.set_graph_minimap_visible(source.get_graph_minimap_visible());
    // Clipboard availability is service-owned (shared across windows), so mirror
    // it to keep Paste enablement correct in floated windows. The companion
    // graph-edit-context-active is per-window focus and is deliberately NOT
    // mirrored -- each window's FocusScope reports its own canvas focus.
    target.set_graph_clipboard_has_fragment(source.get_graph_clipboard_has_fragment());
    target.set_can_create_shader_graph(source.get_can_create_shader_graph());
    // Panel-tab drag state. The drag handlers run on MAIN (floating tabs forward
    // their coordinates there), so mirror the active flag + dragged panel id back
    // to every floating bridge: a floating window's tab `moved`/release logic
    // compares `panel-drag-panel-id` against its own tab, and its tooltip gates on
    // `panel-drag-active`. The preview/avatar overlay itself lives only in
    // MainWindow, so the hovered-leaf/zone/rect fields are main-only.
    target.set_panel_drag_active(source.get_panel_drag_active());
    target.set_panel_drag_panel_id(source.get_panel_drag_panel_id());
    target.set_panel_drag_title(source.get_panel_drag_title());
    target.set_assets_list_view(source.get_assets_list_view());
    target.set_component_filter(source.get_component_filter());
    target.set_reference_filter(source.get_reference_filter());
    target.set_reference_kind(source.get_reference_kind());
    target.set_reference_asset_kind(source.get_reference_asset_kind());
    target.set_reference_collapsed_folders(source.get_reference_collapsed_folders());
    target.set_ui_document_selected_asset_id(source.get_ui_document_selected_asset_id());
    target.set_ui_document_selected_element_id(source.get_ui_document_selected_element_id());
    target.set_ui_document_section_collapsed(source.get_ui_document_section_collapsed());
    target.set_active_tool(source.get_active_tool());
    target.set_reparent_mark_status(source.get_reparent_mark_status());
    target.set_reparent_marked_node_id(source.get_reparent_marked_node_id());
    target.set_can_create_world_2d(source.get_can_create_world_2d());
    target.set_can_create_world_3d(source.get_can_create_world_3d());
    target.set_can_use_render_view_mode(source.get_can_use_render_view_mode());
    target.set_can_use_navigation_overlay(source.get_can_use_navigation_overlay());
    target.set_is_playing(source.get_is_playing());
    target.set_is_paused(source.get_is_paused());
    target.set_play_state_label(source.get_play_state_label());
    target.set_can_enter_play(source.get_can_enter_play());
    target.set_can_stop_play(source.get_can_stop_play());
    target.set_can_pause_play(source.get_can_pause_play());
    target.set_can_step_frame(source.get_can_step_frame());
    target.set_is_building(source.get_is_building());
    target.set_text_input_focused(source.get_text_input_focused());
    target.set_game_view_profiles(source.get_game_view_profiles());
    target.set_game_view_profile_index(source.get_game_view_profile_index());
    target.set_game_view_profile_aspect(source.get_game_view_profile_aspect());
    target.set_game_view_stats(source.get_game_view_stats());
    target.set_game_view_frame(source.get_game_view_frame());
    target.set_game_view_camera_status(source.get_game_view_camera_status());
}

/// Seed a freshly-created floating window's MenuBar models from the main window's
/// bridge. The scalar gating/label properties the MenuBar reads (undo-label,
/// can-undo, is-playing, has-selection, inspector-can-rename, text-input-focused,
/// …) are already mirrored by [`copy_bridge_view_state`] and the snapshot sinks;
/// this covers the two models the MenuBar iterates that those paths do not touch.
///
/// `window-menu` is shared by handle: the dock's `push_models` mutates the same
/// persistent `Rc<VecModel>` in place (never swapping the `ModelRc`), so handing
/// the floating bridge that same `ModelRc` keeps its Window menu live across every
/// later dock mutation with no re-push. `recent-project-rows` is replaced wholesale
/// on each launcher mutation, so this only seeds the current handle; the live feed
/// comes from `refresh_recent_project_rows`, which re-mirrors to every floating
/// window on open / open-recent / clear.
pub(super) fn bind_menu_models(source: &EditorBridge<'_>, target: &EditorBridge<'_>) {
    target.set_window_menu(source.get_window_menu());
    target.set_recent_project_rows(source.get_recent_project_rows());
    target.set_node_create_menu_entries(source.get_node_create_menu_entries());
    target.set_managed_menu_items(source.get_managed_menu_items());
}

pub(super) fn sync_all_surfaces_to_floating(
    window: &MainWindow,
    floating: &FloatingPanelWindow,
    snapshot: &EditorPanelSnapshot,
) {
    THUMBS.with(|thumbs| {
        let source = window.global::<EditorBridge>();
        let target = floating.global::<EditorBridge>();
        copy_bridge_view_state(&source, &target);
        dock::sinks::sync_all(floating, snapshot, thumbs);
        target.set_viewport_frame(source.get_viewport_frame());
        target.set_viewport_overlay_frame(source.get_viewport_overlay_frame());
        target.set_game_view_frame(source.get_game_view_frame());
    });
}

/// Set the shared `text-input-focused` flag on the main window and every floating
/// panel window. The native macOS menu bar is per-OS-window, so the Edit menu's
/// `!text-input-focused` gates must agree across every window: a field focused in
/// any window (or the root scope reclaiming focus) drives every menu bar through
/// this one fan-out, so the flag never goes stale on a non-emitting window.
pub(super) fn set_text_input_focused_surfaces(window: &MainWindow, focused: bool) {
    window
        .global::<EditorBridge>()
        .set_text_input_focused(focused);
    for_each_floating_window(|floating| {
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
pub(super) fn clear_panel_drag(window: &MainWindow) {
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
    for_each_floating_window(|floating| {
        reset_drag(&floating.global::<EditorBridge>());
        reset_tooltip(&floating.global::<Tooltips>());
    });
}

/// Mirror the background-build flag onto the main window and every floating panel
/// so the Build Scripts entry points and the Play button gate consistently
/// wherever the File menu / toolbar is shown.
pub(super) fn set_is_building_surfaces(window: &MainWindow, building: bool) {
    window.global::<EditorBridge>().set_is_building(building);
    for_each_floating_window(|floating| {
        floating.global::<EditorBridge>().set_is_building(building);
    });
}

/// Mirror an inspector field commit's error state (or its clearing) onto the
/// main window and every floating panel, so a field's error border/tooltip
/// shows wherever that row is displayed. `stamp` is the failing row's
/// `row-stamp` identity ("" clears the error); `message` is the human-readable
/// text shown in the field's tooltip.
pub(super) fn set_inspector_field_error_surfaces(window: &MainWindow, stamp: &str, message: &str) {
    let stamp = SharedString::from(stamp);
    let message = SharedString::from(message);
    let set = |bridge: &EditorBridge<'_>| {
        bridge.set_inspector_field_error_stamp(stamp.clone());
        bridge.set_inspector_field_error_message(message.clone());
    };
    set(&window.global::<EditorBridge>());
    for_each_floating_window(|floating| {
        set(&floating.global::<EditorBridge>());
    });
}

pub(super) fn sync_game_view_camera_status_surfaces(window: &MainWindow, status: String) {
    let status = SharedString::from(status);
    window
        .global::<EditorBridge>()
        .set_game_view_camera_status(status.clone());
    for_each_floating_window(|floating| {
        floating
            .global::<EditorBridge>()
            .set_game_view_camera_status(status.clone());
    });
}
