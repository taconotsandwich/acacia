use acacia_editor::state::EditorPanelSnapshot;
use slint::ComponentHandle;

use crate::dock::sinks::BridgeSurface;
use crate::thumbnails::ThumbnailCache;
use crate::{
    dock, AnimationContract, AssetPreviewContract, AssetStructureContract, AssetsContract,
    BuildContract, EditorBridge, FloatingPanelWindow, GameViewContract, GraphContract,
    InspectorContract, LogContract, MainWindow, TimelineContract, ViewportContract,
    WorldHierarchyContract,
};

/// Mirror MAIN's UI-owned view state onto one floating panel window.
///
/// Every Slint global is per-component-instance, so a floating window carries
/// its own copy of the bridge AND of each panel contract global. This is the one
/// fan-out point: a panel group that moves its view state onto a contract global
/// adds its own `copy_*_view_state` here, and the floating copies keep tracking
/// MAIN exactly as they did while the state lived on the bridge.
pub(super) fn copy_panel_view_state(source: &MainWindow, target: &FloatingPanelWindow) {
    let source_surfaces = source.panel_surfaces();
    let target_surfaces = target.panel_surfaces();
    copy_bridge_view_state(source_surfaces.bridge(), target_surfaces.bridge());
    copy_world_hierarchy_view_state(
        source_surfaces.world_hierarchy(),
        target_surfaces.world_hierarchy(),
    );
    copy_asset_structure_view_state(
        source_surfaces.asset_structure(),
        target_surfaces.asset_structure(),
    );
    copy_inspector_view_state(source_surfaces.inspector(), target_surfaces.inspector());
    copy_assets_view_state(source_surfaces.assets(), target_surfaces.assets());
    copy_asset_preview_view_state(
        source_surfaces.asset_preview(),
        target_surfaces.asset_preview(),
    );
    copy_log_view_state(source_surfaces.log(), target_surfaces.log());
    copy_viewport_view_state(source_surfaces.viewport(), target_surfaces.viewport());
    copy_game_view_state(source_surfaces.game_view(), target_surfaces.game_view());
    copy_timeline_view_state(source_surfaces.timeline(), target_surfaces.timeline());
    copy_animation_view_state(source_surfaces.animation(), target_surfaces.animation());
    copy_build_view_state(source_surfaces.build(), target_surfaces.build());
    copy_graph_view_state(
        &source.global::<GraphContract>(),
        &target.global::<GraphContract>(),
    );
}

fn copy_world_hierarchy_view_state(
    source: &WorldHierarchyContract<'_>,
    target: &WorldHierarchyContract<'_>,
) {
    target.set_world_hierarchy_filter(source.get_world_hierarchy_filter());
    target.set_world_hierarchy_collapsed(source.get_world_hierarchy_collapsed());
    // Multi-selection is session-authoritative and arrives through the sinks.
    target.set_world_hierarchy_anchor_id(source.get_world_hierarchy_anchor_id());
    target.set_world_hierarchy_drag_active(source.get_world_hierarchy_drag_active());
    target.set_world_hierarchy_drag_source_id(source.get_world_hierarchy_drag_source_id());
    target.set_world_hierarchy_drag_source_index(source.get_world_hierarchy_drag_source_index());
    target.set_world_hierarchy_drag_target_index(source.get_world_hierarchy_drag_target_index());
    target.set_world_hierarchy_drag_zone(source.get_world_hierarchy_drag_zone());
}

fn copy_asset_structure_view_state(
    source: &AssetStructureContract<'_>,
    target: &AssetStructureContract<'_>,
) {
    target.set_asset_structure_filter(source.get_asset_structure_filter());
    target.set_asset_structure_collapsed(source.get_asset_structure_collapsed());
    target.set_asset_structure_selected_asset_id(source.get_asset_structure_selected_asset_id());
    target.set_asset_structure_selected_id(source.get_asset_structure_selected_id());
    target.set_asset_structure_authorable(source.get_asset_structure_authorable());
}

fn copy_inspector_view_state(source: &InspectorContract<'_>, target: &InspectorContract<'_>) {
    target.set_component_filter(source.get_component_filter());
    target.set_reference_filter(source.get_reference_filter());
    target.set_reference_kind(source.get_reference_kind());
    target.set_reference_asset_kind(source.get_reference_asset_kind());
    target.set_reference_collapsed_folders(source.get_reference_collapsed_folders());
}

fn copy_assets_view_state(source: &AssetsContract<'_>, target: &AssetsContract<'_>) {
    target.set_assets_list_view(source.get_assets_list_view());
    target.set_asset_thumb_zoom(source.get_asset_thumb_zoom());
    // `asset-filter` is deliberately NOT mirrored: each window's browser keeps
    // its own search text, and its sink reads that window's copy back.
}

fn copy_asset_preview_view_state(
    source: &AssetPreviewContract<'_>,
    target: &AssetPreviewContract<'_>,
) {
    target.set_asset_preview_label(source.get_asset_preview_label());
    target.set_asset_preview_detail(source.get_asset_preview_detail());
    target.set_asset_preview_message(source.get_asset_preview_message());
    target.set_asset_preview_has_preview(source.get_asset_preview_has_preview());
    target.set_asset_preview_ui_document(source.get_asset_preview_ui_document());
    target.set_asset_preview_ui_mode(source.get_asset_preview_ui_mode());
    target.set_asset_preview_frame(source.get_asset_preview_frame());
    target.set_asset_preview_overlay_frame(source.get_asset_preview_overlay_frame());
}

fn copy_log_view_state(source: &LogContract<'_>, target: &LogContract<'_>) {
    target.set_selected_log_index(source.get_selected_log_index());
    target.set_log_show_info(source.get_log_show_info());
    target.set_log_show_warn(source.get_log_show_warn());
    target.set_log_show_error(source.get_log_show_error());
    target.set_log_collapse_duplicates(source.get_log_collapse_duplicates());
}

fn copy_viewport_view_state(source: &ViewportContract<'_>, target: &ViewportContract<'_>) {
    target.set_active_tool(source.get_active_tool());
    target.set_can_use_render_view_mode(source.get_can_use_render_view_mode());
    target.set_viewport_view_mode(source.get_viewport_view_mode());
    target.set_can_use_navigation_overlay(source.get_can_use_navigation_overlay());
    target.set_navigation_overlay_visible(source.get_navigation_overlay_visible());
}

fn copy_game_view_state(source: &GameViewContract<'_>, target: &GameViewContract<'_>) {
    target.set_game_view_profiles(source.get_game_view_profiles());
    target.set_game_view_profile_index(source.get_game_view_profile_index());
    target.set_game_view_profile_aspect(source.get_game_view_profile_aspect());
    target.set_game_view_stats(source.get_game_view_stats());
    target.set_game_view_frame(source.get_game_view_frame());
    target.set_game_view_camera_status(source.get_game_view_camera_status());
}

fn copy_timeline_view_state(source: &TimelineContract<'_>, target: &TimelineContract<'_>) {
    target.set_timeline_playhead_s(source.get_timeline_playhead_s());
    target.set_timeline_selected_track_id(source.get_timeline_selected_track_id());
    target.set_timeline_selected_clip_id(source.get_timeline_selected_clip_id());
    target.set_timeline_drag_active(source.get_timeline_drag_active());
    target.set_timeline_drag_mode(source.get_timeline_drag_mode());
    target.set_timeline_drag_track_id(source.get_timeline_drag_track_id());
    target.set_timeline_drag_clip_id(source.get_timeline_drag_clip_id());
    target.set_timeline_drag_start_s(source.get_timeline_drag_start_s());
    target.set_timeline_drag_duration_s(source.get_timeline_drag_duration_s());
    target.set_timeline_drag_anchor_x(source.get_timeline_drag_anchor_x());
    target.set_timeline_drag_origin_start_s(source.get_timeline_drag_origin_start_s());
    target.set_timeline_drag_origin_duration_s(source.get_timeline_drag_origin_duration_s());
}

fn copy_animation_view_state(source: &AnimationContract<'_>, target: &AnimationContract<'_>) {
    target.set_animation_playhead_s(source.get_animation_playhead_s());
    target.set_animation_selected_key_index(source.get_animation_selected_key_index());
    target.set_animation_selected_key_label(source.get_animation_selected_key_label());
    target.set_animation_selected_key_value(source.get_animation_selected_key_value());
    target.set_animation_selected_key_source(source.get_animation_selected_key_source());
    target.set_animation_selected_key_time_s(source.get_animation_selected_key_time_s());
    target.set_animation_selected_key_duration_s(source.get_animation_selected_key_duration_s());
}

fn copy_build_view_state(source: &BuildContract<'_>, target: &BuildContract<'_>) {
    target.set_build_targets(source.get_build_targets());
    target.set_build_target_index(source.get_build_target_index());
    target.set_build_release_mode(source.get_build_release_mode());
    target.set_build_run_supported(source.get_build_run_supported());
    target.set_build_window_error(source.get_build_window_error());
}

fn copy_graph_view_state(source: &GraphContract<'_>, target: &GraphContract<'_>) {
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
    target.set_graph_content_x(source.get_graph_content_x());
    target.set_graph_content_y(source.get_graph_content_y());
    target.set_graph_content_width(source.get_graph_content_width());
    target.set_graph_content_height(source.get_graph_content_height());
    target.set_graph_pending_port_id(source.get_graph_pending_port_id());
    target.set_graph_snap_enabled(source.get_graph_snap_enabled());
    target.set_graph_minimap_visible(source.get_graph_minimap_visible());
}

fn copy_bridge_view_state(source: &EditorBridge<'_>, target: &EditorBridge<'_>) {
    target.set_viewport_context_kind(source.get_viewport_context_kind());
    target.set_viewport_context_label(source.get_viewport_context_label());
    target.set_viewport_context_detail(source.get_viewport_context_detail());
    target.set_viewport_context_message(source.get_viewport_context_message());
    target.set_viewport_context_has_preview(source.get_viewport_context_has_preview());
    target.set_graph_pan_x(source.get_graph_pan_x());
    target.set_graph_pan_y(source.get_graph_pan_y());
    target.set_graph_zoom(source.get_graph_zoom());
    target.set_graph_clipboard_has_fragment(source.get_graph_clipboard_has_fragment());
    target.set_can_create_shader_graph(source.get_can_create_shader_graph());
    // The main window owns panel dragging; floating bridges mirror its state.
    target.set_panel_drag_active(source.get_panel_drag_active());
    target.set_panel_drag_panel_id(source.get_panel_drag_panel_id());
    target.set_panel_drag_title(source.get_panel_drag_title());
    target.set_ui_document_selected_asset_id(source.get_ui_document_selected_asset_id());
    target.set_ui_document_selected_element_id(source.get_ui_document_selected_element_id());
    target.set_ui_document_section_collapsed(source.get_ui_document_section_collapsed());
    target.set_reparent_mark_status(source.get_reparent_mark_status());
    target.set_reparent_marked_node_id(source.get_reparent_marked_node_id());
    target.set_can_create_world_2d(source.get_can_create_world_2d());
    target.set_can_create_world_3d(source.get_can_create_world_3d());
    target.set_is_playing(source.get_is_playing());
    target.set_is_paused(source.get_is_paused());
    target.set_play_state_label(source.get_play_state_label());
    target.set_can_enter_play(source.get_can_enter_play());
    target.set_can_stop_play(source.get_can_stop_play());
    target.set_can_pause_play(source.get_can_pause_play());
    target.set_can_step_frame(source.get_can_step_frame());
    target.set_is_building(source.get_is_building());
    target.set_text_input_focused(source.get_text_input_focused());
}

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
    thumbnails: &ThumbnailCache,
) {
    let source_viewport = window.global::<ViewportContract>();
    let target_viewport = floating.global::<ViewportContract>();
    let source_game_view = window.global::<GameViewContract>();
    let target_game_view = floating.global::<GameViewContract>();
    copy_panel_view_state(window, floating);
    dock::sinks::sync_all(floating, snapshot, thumbnails);
    target_viewport.set_viewport_frame(source_viewport.get_viewport_frame());
    target_viewport.set_viewport_overlay_frame(source_viewport.get_viewport_overlay_frame());
    target_game_view.set_game_view_frame(source_game_view.get_game_view_frame());
}
