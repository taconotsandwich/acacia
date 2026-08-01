use slint::{ComponentHandle, LogicalPosition, PhysicalPosition};

use crate::{EditorBridge, FloatingPanelWindow, MainWindow};

/// Translate a point reported in `floating`'s own window-relative logical pixels
/// (the natural coordinate space a TouchArea inside it reports, mirroring every
/// other panel-tab drag) into `main`'s window-relative space, by diffing the two
/// windows' OS screen positions. MAIN's drop-zone hit-test (`DockState::leaf_at`
/// via `window_to_area`) expects coordinates relative to MAIN's own client area,
/// so a drag-back gesture armed inside a floating window (finding E26) must be
/// converted before it reaches MAIN's bridge.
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

pub(super) fn wire_floating_action_forwarders(floating: &FloatingPanelWindow, window: &MainWindow) {
    let bridge = floating.global::<crate::EditorActions>();
    let state = floating.global::<EditorBridge>();

    macro_rules! forward_state0 {
        ($on:ident, $invoke:ident) => {{
            let weak = window.as_weak();
            state.$on(move || {
                if let Some(window) = weak.upgrade() {
                    window.global::<EditorBridge>().$invoke();
                }
            });
        }};
    }
    macro_rules! forward_state1 {
        ($on:ident, $invoke:ident, $a:ident) => {{
            let weak = window.as_weak();
            state.$on(move |$a| {
                if let Some(window) = weak.upgrade() {
                    window.global::<EditorBridge>().$invoke($a);
                }
            });
        }};
    }
    macro_rules! forward_state2 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident) => {{
            let weak = window.as_weak();
            state.$on(move |$a, $b| {
                if let Some(window) = weak.upgrade() {
                    window.global::<EditorBridge>().$invoke($a, $b);
                }
            });
        }};
    }
    // Only the graph block below needs a 3-arg bridge-to-bridge forward; keep the
    // macro's presence tied to it so a scriptless/graphless build stays warning-free.
    #[cfg(feature = "editor-package-acacia-graph")]
    macro_rules! forward_state3 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident, $c:ident) => {{
            let weak = window.as_weak();
            state.$on(move |$a, $b, $c| {
                if let Some(window) = weak.upgrade() {
                    window.global::<EditorBridge>().$invoke($a, $b, $c);
                }
            });
        }};
    }
    macro_rules! forward_state7 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident, $c:ident, $d:ident, $e:ident, $f:ident, $g:ident) => {{
            let weak = window.as_weak();
            state.$on(move |$a, $b, $c, $d, $e, $f, $g| {
                if let Some(window) = weak.upgrade() {
                    window
                        .global::<EditorBridge>()
                        .$invoke($a, $b, $c, $d, $e, $f, $g);
                }
            });
        }};
    }

    macro_rules! forward0 {
        ($on:ident, $invoke:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move || {
                if let Some(window) = weak.upgrade() {
                    window.global::<crate::EditorActions>().$invoke();
                }
            });
        }};
    }
    macro_rules! forward1 {
        ($on:ident, $invoke:ident, $a:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a| {
                if let Some(window) = weak.upgrade() {
                    window.global::<crate::EditorActions>().$invoke($a);
                }
            });
        }};
    }
    macro_rules! forward2 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a, $b| {
                if let Some(window) = weak.upgrade() {
                    window.global::<crate::EditorActions>().$invoke($a, $b);
                }
            });
        }};
    }
    macro_rules! forward3 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident, $c:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a, $b, $c| {
                if let Some(window) = weak.upgrade() {
                    window.global::<crate::EditorActions>().$invoke($a, $b, $c);
                }
            });
        }};
    }
    macro_rules! forward4 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident, $c:ident, $d:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a, $b, $c, $d| {
                if let Some(window) = weak.upgrade() {
                    window
                        .global::<crate::EditorActions>()
                        .$invoke($a, $b, $c, $d);
                }
            });
        }};
    }
    macro_rules! forward6 {
        ($on:ident, $invoke:ident, $a:ident, $b:ident, $c:ident, $d:ident, $e:ident, $f:ident) => {{
            let weak = window.as_weak();
            bridge.$on(move |$a, $b, $c, $d, $e, $f| {
                if let Some(window) = weak.upgrade() {
                    window
                        .global::<crate::EditorActions>()
                        .$invoke($a, $b, $c, $d, $e, $f);
                }
            });
        }};
    }
    forward_state7!(
        on_viewport_pointer,
        invoke_viewport_pointer,
        button,
        kind,
        alt,
        shift,
        control,
        x,
        y
    );
    forward_state2!(on_viewport_moved, invoke_viewport_moved, x, y);
    forward_state1!(on_viewport_scroll, invoke_viewport_scroll, delta);
    forward_state2!(on_viewport_key, invoke_viewport_key, key, pressed);
    forward_state0!(on_viewport_frame_selected, invoke_viewport_frame_selected);
    forward_state1!(on_set_viewport_context, invoke_set_viewport_context, kind);
    forward1!(on_select_node, invoke_select_node, id);
    forward1!(
        on_select_node_for_context,
        invoke_select_node_for_context,
        id
    );
    forward3!(
        on_select_node_at,
        invoke_select_node_at,
        id,
        additive,
        range
    );
    forward1!(on_toggle_expand, invoke_toggle_expand, id);
    forward2!(on_set_node_active, invoke_set_node_active, id, active);
    forward3!(on_drop_node, invoke_drop_node, id, target, zone);
    forward2!(
        on_drop_asset_onto_node,
        invoke_drop_asset_onto_node,
        asset,
        node
    );
    forward3!(
        on_drop_asset_onto_viewport,
        invoke_drop_asset_onto_viewport,
        asset,
        x,
        y
    );
    forward1!(
        on_world_hierarchy_filter_changed,
        invoke_world_hierarchy_filter_changed,
        value
    );
    forward1!(
        on_asset_structure_filter_changed,
        invoke_asset_structure_filter_changed,
        value
    );
    forward1!(
        on_toggle_asset_structure_expand,
        invoke_toggle_asset_structure_expand,
        id
    );
    forward1!(
        on_select_asset_structure_row,
        invoke_select_asset_structure_row,
        id
    );
    forward1!(on_create_node_preset, invoke_create_node_preset, key);
    forward0!(on_duplicate_node, invoke_duplicate_node);
    forward0!(on_save_node_asset, invoke_save_node_asset);
    forward0!(on_apply_node_asset, invoke_apply_node_asset);
    forward0!(on_unpack_node_instance, invoke_unpack_node_instance);
    forward0!(on_delete_node, invoke_delete_node);
    forward1!(on_rename_node, invoke_rename_node, name);
    forward2!(
        on_edit_transform_field,
        invoke_edit_transform_field,
        field,
        value
    );
    forward3!(
        on_edit_component_field,
        invoke_edit_component_field,
        component,
        field,
        value
    );
    forward6!(
        on_edit_array,
        invoke_edit_array,
        route,
        node_id,
        component,
        field_key,
        op,
        index
    );
    forward3!(
        on_edit_script_field,
        invoke_edit_script_field,
        script,
        field,
        value
    );
    forward4!(
        on_edit_reference_type,
        invoke_edit_reference_type,
        owner,
        field,
        type_id,
        script
    );
    forward2!(on_edit_asset_field, invoke_edit_asset_field, field, value);
    #[cfg(feature = "editor-package-acacia-animation3d")]
    forward1!(
        on_animation_set_sample_rate,
        invoke_animation_set_sample_rate,
        value
    );
    #[cfg(feature = "editor-package-acacia-animation3d")]
    forward2!(
        on_animation_set_key_duration,
        invoke_animation_set_key_duration,
        index,
        value
    );
    forward6!(
        on_edit_layer_mask_bit,
        invoke_edit_layer_mask_bit,
        route,
        component,
        field_key,
        raw_mask,
        bit,
        checked
    );
    forward2!(
        on_edit_project_setting,
        invoke_edit_project_setting,
        field,
        value
    );
    #[cfg(feature = "editor-package-acacia-ui")]
    forward2!(
        on_select_ui_element,
        invoke_select_ui_element,
        asset,
        element
    );
    #[cfg(feature = "editor-package-acacia-ui")]
    forward4!(
        on_edit_ui_element_field,
        invoke_edit_ui_element_field,
        asset,
        element,
        field,
        value
    );
    forward4!(
        on_edit_node_asset_field,
        invoke_edit_node_asset_field,
        asset,
        node,
        field,
        value
    );
    #[cfg(feature = "editor-package-acacia-ui")]
    forward3!(
        on_edit_css_stylesheet_field,
        invoke_edit_css_stylesheet_field,
        asset,
        field,
        value
    );
    #[cfg(feature = "editor-package-acacia-ui")]
    forward3!(
        on_insert_ui_template,
        invoke_insert_ui_template,
        asset,
        parent,
        template
    );
    #[cfg(feature = "editor-package-acacia-ui")]
    forward1!(
        on_prepare_ui_document_authoring,
        invoke_prepare_ui_document_authoring,
        asset
    );
    #[cfg(feature = "editor-package-acacia-ui")]
    forward0!(
        on_toggle_ui_document_section,
        invoke_toggle_ui_document_section
    );
    #[cfg(feature = "editor-package-acacia-ui")]
    forward3!(on_drop_ui_element, invoke_drop_ui_element, id, target, zone);
    #[cfg(feature = "editor-package-acacia-ui")]
    forward2!(
        on_delete_ui_element,
        invoke_delete_ui_element,
        asset,
        element
    );
    #[cfg(feature = "editor-package-acacia-ui")]
    forward2!(
        on_duplicate_ui_element,
        invoke_duplicate_ui_element,
        asset,
        element
    );
    #[cfg(feature = "editor-package-acacia-ui")]
    forward1!(on_rename_ui_element, invoke_rename_ui_element, value);
    #[cfg(feature = "editor-package-acacia-ui")]
    forward_state2!(on_preview_pick_element, invoke_preview_pick_element, nx, ny);
    forward1!(on_set_inspector_locked, invoke_set_inspector_locked, locked);
    forward1!(on_set_inspector_debug, invoke_set_inspector_debug, debug);
    forward1!(
        on_component_filter_changed,
        invoke_component_filter_changed,
        value
    );
    forward2!(
        on_reference_picker_opened,
        invoke_reference_picker_opened,
        kind,
        asset_kind
    );
    forward1!(
        on_reference_filter_changed,
        invoke_reference_filter_changed,
        value
    );
    forward1!(
        on_reference_toggle_folder,
        invoke_reference_toggle_folder,
        path
    );
    forward2!(on_attach_component, invoke_attach_component, kind, value);
    forward1!(on_remove_component, invoke_remove_component, component);
    forward1!(on_reset_component, invoke_reset_component, component);
    forward1!(on_detach_script, invoke_detach_script, script);
    forward2!(
        on_set_script_enabled,
        invoke_set_script_enabled,
        script,
        enabled
    );
    forward1!(on_toggle_section_fold, invoke_toggle_section_fold, key);
    forward1!(
        on_set_all_sections_folded,
        invoke_set_all_sections_folded,
        collapsed
    );
    forward2!(on_revert_field, invoke_revert_field, component, field);
    forward0!(on_revert_all, invoke_revert_all);
    forward0!(on_mark_reparent_source, invoke_mark_reparent_source);
    forward0!(on_move_into_selected, invoke_move_into_selected);
    forward0!(on_undo, invoke_undo);
    forward0!(on_redo, invoke_redo);
    // Edit > Project Settings...: switch the inspector to the project-settings
    // target. The only MenuBar callback the panel-content forwarders did not
    // already cover (no panel emits it), so a floated menu's entry was inert.
    forward0!(on_select_project_settings, invoke_select_project_settings);
    forward0!(on_save_world, invoke_save_world);
    forward1!(on_file_new_world_kind, invoke_file_new_world_kind, kind);
    forward0!(on_file_open_world, invoke_file_open_world);
    forward0!(on_file_save_world_as, invoke_file_save_world_as);
    forward0!(on_file_close_world, invoke_file_close_world);
    // File > Exit from a floating window's menu bar: forward to the main
    // bridge, which runs the unsaved-changes guard and hides the (single,
    // main) window.
    forward0!(on_file_exit, invoke_file_exit);
    forward0!(on_file_open_project, invoke_file_open_project);
    forward0!(on_file_new_project, invoke_file_new_project);
    forward1!(
        on_file_open_recent_project,
        invoke_file_open_recent_project,
        path
    );
    forward0!(
        on_file_clear_recent_projects,
        invoke_file_clear_recent_projects
    );
    forward0!(on_clear_selection, invoke_clear_selection);
    forward0!(on_restore_root_focus, invoke_restore_root_focus);
    // A field focused in a floating window must gate every window's menu bar too,
    // so forward to the main bridge's fan-out (it re-broadcasts to all surfaces,
    // including this floating one).
    forward_state1!(on_set_text_focus, invoke_set_text_focus, focused);
    forward0!(on_enter_play, invoke_enter_play);
    forward0!(on_exit_play, invoke_exit_play);
    forward0!(on_pause_play, invoke_pause_play);
    forward0!(on_step_frame, invoke_step_frame);
    forward0!(on_build_scripts, invoke_build_scripts);
    // File > Build... from a floating window's menu bar: forward to the main
    // bridge, which focuses/opens the docked Build panel.
    forward0!(on_open_build_window, invoke_open_build_window);
    forward1!(on_cancel_job, invoke_cancel_job, id);
    forward0!(on_clear_finished_jobs, invoke_clear_finished_jobs);
    forward1!(on_set_tool, invoke_set_tool, tool);
    forward1!(on_select_asset, invoke_select_asset, id);
    forward1!(on_open_reference_asset, invoke_open_reference_asset, id);
    forward1!(on_select_folder, invoke_select_folder, folder);
    forward1!(on_asset_filter_changed, invoke_asset_filter_changed, value);
    forward0!(on_import_asset, invoke_import_asset);
    forward0!(on_reimport_asset, invoke_reimport_asset);
    forward0!(on_reimport_stale_assets, invoke_reimport_stale_assets);
    forward0!(on_refresh_assets, invoke_refresh_assets);
    forward0!(on_create_folder, invoke_create_folder);
    #[cfg(feature = "editor-package-acacia-render")]
    forward0!(on_create_material, invoke_create_material);
    #[cfg(feature = "editor-package-acacia-graph")]
    forward0!(on_create_shader_graph, invoke_create_shader_graph);
    forward1!(on_create_data_asset, invoke_create_data_asset, type_name);
    #[cfg(feature = "editor-package-acacia-animation3d")]
    forward0!(on_create_animation_clip, invoke_create_animation_clip);
    #[cfg(feature = "editor-package-acacia-timeline")]
    forward0!(on_create_timeline, invoke_create_timeline);
    #[cfg(feature = "editor-package-acacia-ui")]
    forward0!(on_create_ui_document, invoke_create_ui_document);
    forward0!(on_create_script, invoke_create_script);
    #[cfg(feature = "editor-package-acacia-render3d")]
    forward1!(
        on_create_primitive_mesh,
        invoke_create_primitive_mesh,
        shape
    );
    #[cfg(feature = "editor-package-acacia-render3d")]
    forward1!(
        on_create_primitive_mesh_node,
        invoke_create_primitive_mesh_node,
        shape
    );
    forward1!(on_rename_asset, invoke_rename_asset, name);
    forward1!(on_set_asset_labels, invoke_set_asset_labels, labels);
    forward0!(on_move_asset, invoke_move_asset);
    forward0!(on_delete_asset, invoke_delete_asset);
    forward0!(on_open_asset, invoke_open_asset);
    forward0!(on_reveal_asset, invoke_reveal_asset);
    forward0!(on_instantiate_node_asset, invoke_instantiate_node_asset);
    forward1!(on_select_log, invoke_select_log, index);
    forward4!(
        on_set_log_options,
        invoke_set_log_options,
        info,
        warn,
        error,
        collapse
    );
    forward0!(on_clear_log, invoke_clear_log);
    forward1!(on_submit_command, invoke_submit_command, text);
    forward1!(on_select_frame, invoke_select_frame, frame);
    forward1!(on_toggle_profiling, invoke_toggle_profiling, enabled);
    forward1!(on_toggle_follow_live, invoke_toggle_follow_live, enabled);
    forward0!(on_export_trace, invoke_export_trace);
    // Graph canvas callbacks live on EditorBridge (like the viewport's pointer /
    // key callbacks), so they forward bridge-to-bridge via the forward_state
    // macros; only create-shader-graph above is an EditorActions action.
    #[cfg(feature = "editor-package-acacia-graph")]
    {
        forward_state3!(
            on_graph_select_element,
            invoke_graph_select_element,
            kind,
            id,
            additive
        );
        forward_state0!(on_graph_delete_selection, invoke_graph_delete_selection);
        forward_state3!(on_graph_create_node, invoke_graph_create_node, kind, x, y);
        forward_state3!(on_graph_move_node, invoke_graph_move_node, id, x, y);
        forward_state2!(on_graph_connect_ports, invoke_graph_connect_ports, from, to);
        forward_state1!(on_graph_disconnect_edge, invoke_graph_disconnect_edge, id);
        forward_state3!(on_graph_set_viewport, invoke_graph_set_viewport, x, y, zoom);
        forward_state0!(on_graph_frame_selection, invoke_graph_frame_selection);
        // Copy/paste/duplicate: a floating window's Edit menu or context menu
        // fires these on its own bridge; forward them to MAIN, which owns the
        // service and the clipboard. The paste target is a surface-space point in
        // the graph's own coordinates (window-independent), so it forwards raw.
        forward_state0!(on_graph_copy, invoke_graph_copy);
        forward_state2!(on_graph_paste, invoke_graph_paste, x, y);
        forward_state0!(on_graph_duplicate, invoke_graph_duplicate);
        // The enum dropdown is main-owned transient state (its props are never
        // mirrored to floating windows, like the create popover's filter/highlight),
        // so a floating window never opens it. Forwarding the select keeps the graph
        // callback set complete and correct should that state ever be mirrored: it
        // reads main's own enum-field node/property props and commits there.
        forward_state1!(
            on_graph_enum_field_select,
            invoke_graph_enum_field_select,
            value
        );
    }
    // Panel-tab drag: a tab dragged in a FLOATING window (either its own
    // drag-back tab strip, finding E26, or -- for completeness -- any future
    // floating tab strip) streams its window-relative coordinates to MAIN, which
    // owns the single DockState and the drag overlay. (A cancelled grab carries
    // no coordinates, so panel-drag-cancelled forwards with the generic macro
    // below.) Unlike the other forwarders, these three cannot use the generic
    // macros verbatim: MAIN's
    // drop-zone hit-test expects MAIN-window-relative coordinates, but a
    // TouchArea inside the floating window naturally reports points relative to
    // ITS OWN window. `on_panel_drag_started` also has to mirror `panel-drag-
    // active`/`panel-drag-panel-id` onto the floating window's own bridge
    // instance (a separate copy from MAIN's), since the SAME floating tab's
    // `moved` handler re-checks those properties on every subsequent move to
    // decide whether the drag is already armed.
    {
        let weak_main = window.as_weak();
        let weak_floating = floating.as_weak();
        bridge.on_panel_drag_started(move |panel| {
            if let Some(floating) = weak_floating.upgrade() {
                let floating_bridge = floating.global::<EditorBridge>();
                floating_bridge.set_panel_drag_active(true);
                floating_bridge.set_panel_drag_panel_id(panel.clone());
            }
            if let Some(window) = weak_main.upgrade() {
                window
                    .global::<crate::EditorActions>()
                    .invoke_panel_drag_started(panel);
            }
        });
    }
    {
        let weak_main = window.as_weak();
        let weak_floating = floating.as_weak();
        bridge.on_panel_drag_moved(move |x, y| {
            let (Some(floating), Some(window)) = (weak_floating.upgrade(), weak_main.upgrade())
            else {
                return;
            };
            let (mx, my) = floating_point_to_main_window(&floating, &window, x, y);
            window
                .global::<crate::EditorActions>()
                .invoke_panel_drag_moved(mx, my);
        });
    }
    {
        let weak_main = window.as_weak();
        let weak_floating = floating.as_weak();
        bridge.on_panel_drag_dropped(move |x, y| {
            let (Some(floating), Some(window)) = (weak_floating.upgrade(), weak_main.upgrade())
            else {
                return;
            };
            let (mx, my) = floating_point_to_main_window(&floating, &window, x, y);
            window
                .global::<crate::EditorActions>()
                .invoke_panel_drag_dropped(mx, my);
        });
    }
    forward0!(on_panel_drag_cancelled, invoke_panel_drag_cancelled);
    forward1!(on_dock_floating_panel, invoke_dock_floating_panel, panel);
    forward2!(on_select_tab, invoke_select_tab, leaf, tab);
    forward2!(on_drag_splitter, invoke_drag_splitter, index, cursor);
    forward2!(on_dock_area_resized, invoke_dock_area_resized, w, h);
    forward2!(on_dock_area_origin, invoke_dock_area_origin, x, y);
    forward1!(on_toggle_panel, invoke_toggle_panel, panel);
    forward4!(on_drop_panel, invoke_drop_panel, leaf, panel, nx, ny);
    forward0!(on_reset_layout, invoke_reset_layout);
    forward0!(on_save_layout, invoke_save_layout);
    forward1!(on_run_managed_command, invoke_run_managed_command, command);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_floating_point_matches_same_scale_behavior() {
        // At equal DPI the ratio is 1.0, so this must reduce to plain origin-diff
        // plus the raw point -- the pre-fix arithmetic for the common case.
        let floating_pos = PhysicalPosition::new(300, 150);
        let main_pos = PhysicalPosition::new(100, 50);

        let (mx, my) = translate_floating_point(floating_pos, main_pos, 1.0, 1.0, 20.0, 10.0);

        assert_eq!((mx, my), (220.0, 110.0));
    }

    #[test]
    fn translate_floating_point_rescales_the_point_at_mismatched_dpi() {
        // Floating window lives on a 2x-scaled monitor, main on a 1x monitor.
        // The origins still convert with MAIN's scale (ms = 1.0): (400-100)/1 =
        // 300, (200-50)/1 = 150. The incoming point converts with fs/ms = 2.0:
        // 20*2 = 40, 10*2 = 20.
        let floating_pos = PhysicalPosition::new(400, 200);
        let main_pos = PhysicalPosition::new(100, 50);

        let (mx, my) = translate_floating_point(floating_pos, main_pos, 2.0, 1.0, 20.0, 10.0);

        assert_eq!((mx, my), (340.0, 170.0));
    }
}
