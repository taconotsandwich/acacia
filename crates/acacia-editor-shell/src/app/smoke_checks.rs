use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::panels;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor::state::SectionKind;
use slint::{ComponentHandle, Model};

use super::floating_windows::FloatingWindows;
use super::surface_sync::sync_hints_surfaces;
use crate::{EditorBridge, InspectorContract, MainWindow};
use acacia_editor::dock::controller::DockState;
use acacia_editor_host::thumbnails::ThumbnailCache;

fn smoke_error(message: impl Into<String>) -> std::io::Error {
    std::io::Error::other(format!("acacia-editor-shell smoke: {}", message.into()))
}

fn run_smoke_command(
    session: &Rc<RefCell<EditorSession>>,
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
    command: impl FnOnce(&mut EditorSession) -> EditorCommandResult,
) -> EditorCommandResult {
    let result = command(&mut session.borrow_mut());
    let snapshot = session.borrow().snapshot();
    sync_hints_surfaces(
        window,
        &snapshot,
        &result.refresh_hints,
        floating_windows,
        thumbnails,
    );
    result
}

pub(super) fn smoke_assert_dock_float_round_trip(
    dock: &mut DockState,
    window: &MainWindow,
) -> Result<(), std::io::Error> {
    let bridge = window.global::<EditorBridge>();
    let default_leaves = slint::Model::row_count(&bridge.get_dock_leaves());
    if !dock.float_panel(panels::INSPECTOR) {
        return Err(smoke_error(
            "Inspector panel should float from the default dock",
        ));
    }
    crate::dock::bind::push_models(dock, window);
    let floated_leaves = slint::Model::row_count(&bridge.get_dock_leaves());
    let floated_menu_open = bridge
        .get_window_menu()
        .iter()
        .any(|entry| entry.id.as_str() == panels::INSPECTOR && entry.open);
    if !dock.is_floating(panels::INSPECTOR) || !floated_menu_open {
        return Err(smoke_error(
            "floating Inspector should remain open in the Window menu",
        ));
    }

    if !dock.dock_floating_panel(panels::INSPECTOR) {
        return Err(smoke_error(
            "floating Inspector should dock back into the tree",
        ));
    }
    crate::dock::bind::push_models(dock, window);
    let redocked_leaves = slint::Model::row_count(&bridge.get_dock_leaves());
    let redocked_menu_open = bridge
        .get_window_menu()
        .iter()
        .any(|entry| entry.id.as_str() == panels::INSPECTOR && entry.open);
    if dock.is_floating(panels::INSPECTOR) || !redocked_menu_open {
        return Err(smoke_error(
            "redocked Inspector should not remain floating and should stay open",
        ));
    }
    if redocked_leaves != default_leaves {
        return Err(smoke_error(
            "redocked Inspector should restore its right-side dock leaf",
        ));
    }

    println!(
        "acacia-editor-shell smoke: dock_float panel=inspector default_leaves={default_leaves} \
         floated_leaves={floated_leaves} redocked_leaves={redocked_leaves}",
    );
    Ok(())
}

pub(super) fn smoke_assert_inspector_paths(
    session: &Rc<RefCell<EditorSession>>,
    window: &MainWindow,
    floating_windows: &FloatingWindows,
    thumbnails: &ThumbnailCache<slint::Image>,
) -> Result<(), std::io::Error> {
    let (node_id, node_name, project_name, requires_script_node) = {
        let snapshot = session.borrow().snapshot();
        let requires_script_node = snapshot.project_name == "acacia-browser-quest";
        let scripted = snapshot.nodes.iter().find(|node| !node.scripts.is_empty());
        if requires_script_node && scripted.is_none() {
            return Err(smoke_error(
                "Browser Quest should expose at least one scripted world node",
            ));
        }
        let node = scripted
            .or_else(|| snapshot.nodes.iter().find(|node| node.name != "Root"))
            .or_else(|| snapshot.nodes.first())
            .ok_or_else(|| smoke_error("world node hierarchy should not be empty"))?;
        (
            node.id.clone(),
            node.name.clone(),
            snapshot.project_name,
            requires_script_node,
        )
    };

    let result = run_smoke_command(session, window, floating_windows, thumbnails, {
        let node_id = node_id.clone();
        move |session| session.select_node(&node_id)
    });
    if !result.is_success() {
        return Err(smoke_error(format!(
            "node selection failed for {node_name}: {}",
            result.message
        )));
    }

    let node_snapshot = session.borrow().snapshot();
    let bridge = window.global::<EditorBridge>();
    let inspector = window.global::<InspectorContract>();
    let node_bridge_rows = slint::Model::row_count(&inspector.get_inspector_rows());
    let node_field_rows: usize = node_snapshot
        .inspector_sections
        .iter()
        .map(|section| section.fields.len())
        .sum();
    let script_sections = node_snapshot
        .inspector_sections
        .iter()
        .filter(|section| section.kind == SectionKind::Script)
        .count();
    let script_rows = node_snapshot
        .inspector_sections
        .iter()
        .flat_map(|section| section.fields.iter())
        .filter(|field| field.is_script)
        .count();

    if node_snapshot.selected_node_id != node_id {
        return Err(smoke_error(
            "node selection did not reach the session snapshot",
        ));
    }
    if !node_snapshot.selected_asset_id.is_empty() {
        return Err(smoke_error(
            "node selection should clear the selected asset",
        ));
    }
    if node_snapshot.inspector_sections.is_empty() || node_bridge_rows == 0 {
        return Err(smoke_error("node selection should populate Inspector rows"));
    }
    if bridge.get_inspector_target_name().as_str() != node_name {
        return Err(smoke_error(
            "Inspector target name did not match selected node",
        ));
    }
    if inspector.get_inspector_target_source().as_str() != "World Node" {
        return Err(smoke_error(
            "Inspector target source did not identify a world node",
        ));
    }
    if bridge.get_inspector_target_type().as_str() != "node" {
        return Err(smoke_error(
            "Inspector target type did not identify a world node",
        ));
    }
    if bridge.get_selected_node_id().as_str() != node_id
        || bridge.get_inspector_selection_count() != node_snapshot.selected_node_ids.len() as i32
    {
        return Err(smoke_error(
            "node selection metadata did not reach the Inspector bridge",
        ));
    }
    if !bridge.get_has_inspector_selection()
        || !bridge.get_inspector_can_rename()
        || !inspector.get_inspector_has_enabled_toggle()
    {
        return Err(smoke_error(
            "node Inspector target affordances should be enabled",
        ));
    }
    if requires_script_node && (script_sections == 0 || script_rows == 0) {
        return Err(smoke_error(
            "Browser Quest scripted node should expose script Inspector rows",
        ));
    }

    let (asset_id, asset_name, asset_kind, is_node_asset) = {
        let snapshot = session.borrow().snapshot();
        let asset = snapshot
            .assets
            .iter()
            .find(|asset| !asset.inspector_fields.is_empty())
            .ok_or_else(|| smoke_error("asset browser should expose inspectable assets"))?;
        (
            asset.id.clone(),
            asset.name.clone(),
            asset.kind.clone(),
            acacia_editor::authoring_source::is_node_asset(asset),
        )
    };

    let result = run_smoke_command(session, window, floating_windows, thumbnails, {
        let asset_id = asset_id.clone();
        move |session| session.select_asset(&asset_id)
    });
    if !result.is_success() {
        return Err(smoke_error(format!(
            "asset selection failed for {asset_name}: {}",
            result.message
        )));
    }

    let asset_snapshot = session.borrow().snapshot();
    let asset_bridge_rows = slint::Model::row_count(&inspector.get_inspector_rows());
    let asset_field_rows: usize = asset_snapshot
        .inspector_sections
        .iter()
        .map(|section| section.fields.len())
        .sum();

    if asset_snapshot.selected_asset_id != asset_id {
        return Err(smoke_error(
            "asset selection did not reach the session snapshot",
        ));
    }
    if !asset_snapshot.selected_node_id.is_empty() {
        return Err(smoke_error(
            "asset selection should clear the selected node",
        ));
    }
    if asset_snapshot.inspector_sections.is_empty() || asset_bridge_rows == 0 {
        return Err(smoke_error(
            "asset selection should populate Inspector rows",
        ));
    }
    if bridge.get_selected_asset_name().as_str() != asset_name
        || bridge.get_selected_asset_kind().as_str() != asset_kind
        || bridge.get_selected_asset_path().is_empty()
        || bridge.get_selected_asset_state().is_empty()
    {
        return Err(smoke_error(
            "asset selection metadata did not reach the bridge",
        ));
    }
    if !bridge.get_has_inspector_selection() {
        return Err(smoke_error("asset selection should reach the Inspector"));
    }

    if is_node_asset {
        if bridge.get_inspector_target_type().as_str() != "node-asset" {
            return Err(smoke_error(
                "node-asset target type should identify a node asset",
            ));
        }
        if inspector.get_inspector_target_source().as_str() != format!("Node Asset: {asset_name}") {
            return Err(smoke_error(
                "node-asset target source should identify the selected asset",
            ));
        }
        if bridge.get_inspector_can_rename() || inspector.get_inspector_has_enabled_toggle() {
            return Err(smoke_error(
                "node-asset target should be read-only with no enable toggle",
            ));
        }
        if bridge.get_inspector_target_name().is_empty()
            || inspector.get_inspector_target_kind().is_empty()
            || bridge.get_inspector_target_id().is_empty()
            || bridge.get_inspector_target_id().as_str() == asset_id
        {
            return Err(smoke_error(
                "node-asset target should identify an inner node",
            ));
        }
    } else {
        if bridge.get_inspector_target_name().as_str() != asset_name
            || inspector.get_inspector_target_kind().as_str() != asset_kind
        {
            return Err(smoke_error("Inspector target did not match selected asset"));
        }
        if inspector.get_inspector_target_source().as_str() != "Asset" {
            return Err(smoke_error("asset target source did not identify an asset"));
        }
        if bridge.get_inspector_target_type().as_str() != "asset" {
            return Err(smoke_error(
                "Inspector target type did not identify an asset",
            ));
        }
        if !bridge.get_inspector_can_rename() || inspector.get_inspector_has_enabled_toggle() {
            return Err(smoke_error(
                "asset Inspector target should be renameable with no enable toggle",
            ));
        }
    }

    let result = run_smoke_command(
        session,
        window,
        floating_windows,
        thumbnails,
        move |session| session.select_project_settings(),
    );
    if !result.is_success() {
        return Err(smoke_error(format!(
            "project-settings selection failed: {}",
            result.message
        )));
    }

    let settings_snapshot = session.borrow().snapshot();
    let settings_bridge_rows = slint::Model::row_count(&inspector.get_inspector_rows());
    let settings_field_rows: usize = settings_snapshot
        .inspector_sections
        .iter()
        .map(|section| section.fields.len())
        .sum();

    if settings_snapshot.inspector_target_type != "project-settings" {
        return Err(smoke_error(
            "project-settings selection did not reach the session snapshot",
        ));
    }
    if !settings_snapshot.selected_node_id.is_empty()
        || !settings_snapshot.selected_asset_id.is_empty()
    {
        return Err(smoke_error(
            "project-settings selection should clear the node/asset target",
        ));
    }
    if settings_snapshot.inspector_sections.is_empty() || settings_bridge_rows == 0 {
        return Err(smoke_error(
            "project-settings selection should populate Inspector rows",
        ));
    }
    if bridge.get_inspector_target_type().as_str() != "project-settings" {
        return Err(smoke_error(
            "Inspector target type did not identify project settings",
        ));
    }
    if bridge.get_inspector_target_name().as_str() != "Project Settings" {
        return Err(smoke_error(
            "Inspector target name did not identify project settings",
        ));
    }
    if !bridge.get_has_inspector_selection()
        || bridge.get_inspector_can_rename()
        || inspector.get_inspector_has_enabled_toggle()
    {
        return Err(smoke_error(
            "project-settings Inspector target affordances should be read-only",
        ));
    }

    println!(
        "acacia-editor-shell smoke: inspector project=\"{project_name}\" node=\"{node_name}\" \
         node_sections={node_sections} node_fields={node_field_rows} node_bridge_rows={node_bridge_rows} \
         script_sections={script_sections} script_rows={script_rows} asset=\"{asset_name}\" \
         asset_kind=\"{asset_kind}\" asset_sections={asset_sections} asset_fields={asset_field_rows} \
         asset_bridge_rows={asset_bridge_rows} settings_sections={settings_sections} \
         settings_fields={settings_field_rows} settings_bridge_rows={settings_bridge_rows}",
        node_sections = node_snapshot.inspector_sections.len(),
        asset_sections = asset_snapshot.inspector_sections.len(),
        settings_sections = settings_snapshot.inspector_sections.len(),
    );
    Ok(())
}
