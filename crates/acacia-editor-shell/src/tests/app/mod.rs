use super::inspector_helpers::{
    array_path_from_field_key, component_array_op_from, inspector_row_stamp, layer_mask_bit_set,
    reparent_mark_status,
};
use super::play_session::{play_chrome_state, play_session_state_label, PlayChromeState};
use super::selection_helpers::{
    active_after_selection, compute_selection, viewport_selection_toggle,
};
use super::{
    append_toast, build_target_for_project, default_new_project_template_id,
    editor_package_capabilities_for_project, enabled_build_targets_for_project, game_view_profile,
    game_view_profile_labels, game_view_render_metrics, game_view_render_metrics_with_fallback,
    host_target_index, host_target_token, managed_menu_entries,
    missing_editor_packages_for_project, node_create_menu_entries,
    note_settings_apply_on_next_play, panel_point_to_buffer_px, parse_labels,
    play_can_step_one_state, play_key_name, play_should_step_state, play_text_input,
    project_settings_categories, remove_toast, render_authoring_capabilities_for_project,
    resolve_control_route, save_world_as_filename_seed, template_preset_rows,
    viewport_should_consume_play_snapshot, world_open_argument, AssetEntry, ControlRoute,
    EditorCommandResult, EditorPackageCapabilities, EditorSession, LiveArguments, PlayAction,
    RenderBufferMetrics, TimelineScrubAction, ToastKind, ViewportSurfaceMetrics,
};
use crate::managed_editor::{
    AssetActionDeclaration, AssetPreviewProviderDeclaration, CommandDeclaration,
    ComponentTypeDeclaration, EditorOverlayDeclaration, EditorToolDeclaration,
    EditorWindowDeclaration, InspectorEditorDeclaration, ManagedEditorDeclarations,
    ManagedTypeDeclaration, MenuItemDeclaration, NodeCreationDeclaration, ShortcutDeclaration,
};
use acacia_editor::play::PlaySessionState;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::presentation::preview::UiDocumentPreviewMode;
use acacia_editor::project_paths::{node_asset_stem, unique_asset_stem, unique_folder_name};
use acacia_editor::session::{EditorCommandErrorKind, EditorRefreshHint};
use acacia_editor::state::{ComponentArrayOp, NewNodeParent, NodeDimension};
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor_host::viewport_preview::ui_document_preview_world;
use slint::Model;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn joined_ui_source(cache: &'static OnceLock<String>, parts: &[&str]) -> &'static str {
    cache.get_or_init(|| parts.concat()).as_str()
}

fn main_ui_source() -> &'static str {
    static SOURCE: OnceLock<String> = OnceLock::new();
    joined_ui_source(
        &SOURCE,
        &[
            include_str!("../../../ui/main.slint"),
            include_str!("../../../ui/editor_workspace.slint"),
            include_str!("../../../ui/new_project_dialog.slint"),
        ],
    )
}

fn bridge_ui_source() -> &'static str {
    static SOURCE: OnceLock<String> = OnceLock::new();
    joined_ui_source(
        &SOURCE,
        &[
            include_str!("../../../ui/bridge.slint"),
            include_str!("../../../ui/editor_actions.slint"),
            include_str!("../../../ui/bridge/models.slint"),
        ],
    )
}

fn dock_region_ui_source() -> &'static str {
    static SOURCE: OnceLock<String> = OnceLock::new();
    joined_ui_source(
        &SOURCE,
        &[
            include_str!("../../../ui/dock/region.slint"),
            include_str!("../../../ui/dock/panel_body.slint"),
            include_str!("../../../ui/dock/leaf.slint"),
            include_str!("../../../ui/dock/split_handle.slint"),
            include_str!("../../../ui/dock/floating_window.slint"),
        ],
    )
}

fn assets_ui_source() -> &'static str {
    static SOURCE: OnceLock<String> = OnceLock::new();
    joined_ui_source(
        &SOURCE,
        &[
            include_str!("../../../ui/panels/assets.slint"),
            include_str!("../../../ui/panels/assets_contract.slint"),
            include_str!("../../../ui/panels/asset_content.slint"),
            include_str!("../../../ui/panels/asset_list.slint"),
            include_str!("../../../ui/panels/asset_grid.slint"),
        ],
    )
}

fn hierarchy_ui_source() -> &'static str {
    static SOURCE: OnceLock<String> = OnceLock::new();
    joined_ui_source(
        &SOURCE,
        &[
            include_str!("../../../ui/panels/hierarchy.slint"),
            include_str!("../../../ui/panels/hierarchy_drag.slint"),
            include_str!("../../../ui/panels/hierarchy_header.slint"),
            include_str!("../../../ui/panels/world_hierarchy.slint"),
            include_str!("../../../ui/panels/world_hierarchy_contract.slint"),
            include_str!("../../../ui/panels/asset_structure.slint"),
            include_str!("../../../ui/panels/asset_structure_contract.slint"),
        ],
    )
}

fn inspector_ui_source() -> &'static str {
    static SOURCE: OnceLock<String> = OnceLock::new();
    joined_ui_source(
        &SOURCE,
        &[
            include_str!("../../../ui/panels/inspector.slint"),
            include_str!("../../../ui/panels/inspector_contract.slint"),
            include_str!("../../../ui/panels/inspector/primitives.slint"),
            include_str!("../../../ui/panels/inspector/references.slint"),
            include_str!("../../../ui/panels/inspector/headers.slint"),
            include_str!("../../../ui/panels/inspector/ui_rows.slint"),
            include_str!("../../../ui/panels/inspector/field_scalars.slint"),
            include_str!("../../../ui/panels/inspector/field_vectors.slint"),
            include_str!("../../../ui/panels/inspector/field_values.slint"),
            include_str!("../../../ui/panels/inspector/field_editor.slint"),
            include_str!("../../../ui/panels/inspector/rows.slint"),
            include_str!("../../../ui/panels/inspector/picker.slint"),
        ],
    )
}

// The transport pill (TransportCluster) plus the two render-surface panels that
// overlay it. Joining them lets the transport contracts assert the shared
// component's chrome/gating alongside its top-right instantiation in each panel.
fn transport_ui_source() -> &'static str {
    static SOURCE: OnceLock<String> = OnceLock::new();
    joined_ui_source(
        &SOURCE,
        &[
            include_str!("../../../ui/transport.slint"),
            include_str!("../../../ui/panels/viewport.slint"),
            include_str!("../../../ui/panels/game_view.slint"),
        ],
    )
}

mod build_targets;
mod render_scheduling;
mod viewport_presentation;

fn asset_at(path: &str) -> AssetEntry {
    AssetEntry::new(format!("id-{path}"), "name", "acacia.loader.text", path)
}

fn write_package_test_project(project: &Path, packages: &[&str]) {
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            r#"[project]
name = "package-test"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [{enabled}]
"#
        ),
    )
    .unwrap();
}

mod architecture_contracts;
mod asset_previews;
mod assets_and_builds;
mod authoring_surfaces;
mod background_work_contracts;
mod cfg_token_contract;
mod context_menus;
#[cfg(feature = "editor-package-acacia-editor")]
mod control_socket_parity;
mod controls_logic;
mod dock_tooltips;
mod floating_drag;
mod floating_wiring;
mod focus_and_scroll;
mod game_view_input_mapping;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph_canvas;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph_menus_and_minimap;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph_origin;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph_popovers;
mod icons_and_declarations;
mod inspector_wiring;
mod live_routes_and_surfaces;
mod native_menu_contracts;
mod owner_contract;
mod panel_drag;
mod play_and_tooltips;
mod play_child_lifecycle;
mod play_presentation;
mod play_sessions;
mod production_modules;
mod project_paths;
mod scrubber_source;
mod selection;
mod session_authority;
mod settings_dispatch;
mod source_contract;
mod source_contract_tests;
mod toasts_and_assets;
mod transport_and_dock;
mod ui_resource_contracts;
mod use_contract;
mod wire_signature_contract;
