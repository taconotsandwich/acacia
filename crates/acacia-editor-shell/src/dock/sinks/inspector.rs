use acacia_editor::presentation::inspector::{
    blank_inspector_row, inspector_section_rows_for_mode, is_internal_node_section,
    InspectorOptions,
};
use std::rc::Rc;

use acacia_editor::state::EditorPanelSnapshot;
use slint::{Model, ModelRc, SharedString, VecModel};

use crate::dock::projection::replace_model_rows;
use crate::{InspectorContract, InspectorRow};

use super::target::{set_inspector_target, UiElementInspectorTarget};
use super::{vec_model, PanelSurfaces};
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::presentation::asset_inspector::css_asset_inspector_rows;
use acacia_editor::presentation::asset_inspector::node_asset_inspector_rows;
use acacia_editor::presentation::options::{
    component_options, component_picker_message, component_picker_needs_build, reference_options,
};
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::presentation::ui_document::ui_document_inspector_rows;

pub(super) fn set_inspector(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    let inspector = surfaces.inspector();
    let view = &snapshot.presentation.inspector;
    inspector.set_component_filter(view.component_filter.as_str().into());
    inspector.set_reference_kind(view.reference.kind.as_str().into());
    inspector.set_reference_asset_kind(view.reference.asset_kind.as_str().into());
    inspector.set_reference_filter(view.reference.tree.filter.as_str().into());
    inspector.set_reference_collapsed_folders(vec_model(
        view.reference
            .tree
            .collapsed
            .iter()
            .map(|id| id.as_str().into())
            .collect(),
    ));
    // Build the asset/node option models once per sync; every "asset"/"node"
    // row shares the same picker model via cheap ref-count clones.
    let options = InspectorOptions::from_snapshot(snapshot);
    #[cfg(feature = "editor-package-acacia-ui")]
    let ui_rows = ui_document_inspector_rows(
        snapshot,
        bridge.get_ui_document_selected_asset_id().as_str(),
        bridge.get_ui_document_selected_element_id().as_str(),
        bridge.get_ui_document_section_collapsed(),
    );
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let ui_rows: Option<()> = None;

    // Flatten the section model into a single row list for the inspector: a
    // header pseudo-row per section, followed by its field rows unless the
    // section is collapsed.
    let mut rows = Vec::new();
    #[cfg(feature = "editor-package-acacia-ui")]
    let ui_element_focused = ui_rows.as_ref().is_some_and(|ui_rows| {
        ui_rows.focused_element
            && surfaces
                .asset_structure()
                .get_asset_structure_selected_asset_id()
                .as_str()
                == ui_rows.selected_asset_id.as_str()
            && surfaces
                .asset_structure()
                .get_asset_structure_selected_id()
                .as_str()
                == ui_rows.selected_element_id.as_str()
    });
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let ui_element_focused = false;
    #[cfg(feature = "editor-package-acacia-ui")]
    let focused_ui_element_target = ui_rows
        .as_ref()
        .filter(|_| ui_element_focused)
        .map(UiElementInspectorTarget::from);
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let focused_ui_element_target: Option<UiElementInspectorTarget> = None;
    if !ui_element_focused {
        for section in snapshot
            .inspector_sections
            .iter()
            .filter(|section| snapshot.inspector_debug || !is_internal_node_section(section))
        {
            rows.extend(inspector_section_rows_for_mode(
                section,
                &options,
                snapshot.inspector_debug,
            ));
        }
        if let Some(node_rows) = node_asset_inspector_rows(
            snapshot,
            surfaces
                .asset_structure()
                .get_asset_structure_selected_id()
                .as_str(),
        ) {
            rows.extend(node_rows);
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        {
            if let Some(css_rows) = css_asset_inspector_rows(
                snapshot,
                surfaces
                    .asset_structure()
                    .get_asset_structure_selected_id()
                    .as_str(),
            ) {
                rows.extend(css_rows);
            }
        }
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    if let Some(ui_rows) = ui_rows {
        bridge.set_ui_document_selected_asset_id(SharedString::from(
            ui_rows.selected_asset_id.as_str(),
        ));
        bridge.set_ui_document_selected_element_id(SharedString::from(
            ui_rows.selected_element_id.as_str(),
        ));
        rows.extend(ui_rows.rows);
    } else {
        bridge.set_ui_document_selected_asset_id(SharedString::new());
        bridge.set_ui_document_selected_element_id(SharedString::new());
        bridge.set_ui_document_section_collapsed(false);
    }
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let _ = ui_rows;
    // Trailing action band, formerly a bottom-pinned footer. It now rides the
    // ListView as the last row (Slint 1.17 forbids any static/`if` child beside
    // the single `for`, so the band must be a real model row). The delegate
    // (`inspector-actions` in rows.slint) reads the live target type/selection
    // to render Add Component / the multi-select notice / Open+Reimport, and
    // collapses to a 0px no-op for every non-node/non-asset target.
    rows.push(blank_inspector_row("inspector-actions"));
    set_inspector_rows_preserving(inspector, rows.into_iter().map(Into::into).collect());
    bridge.set_selected_node_id(SharedString::from(snapshot.selected_node_id.as_str()));
    bridge.set_selected_node_name(SharedString::from(snapshot.selected_node_name.as_str()));
    bridge.set_inspector_target_id(SharedString::from(snapshot.inspector_target_id.as_str()));
    bridge.set_inspector_selection_count(snapshot.inspector_selection_count as i32);
    inspector.set_inspector_locked(snapshot.inspector_locked);
    inspector.set_inspector_debug(snapshot.inspector_debug);
    set_inspector_target(surfaces, snapshot, focused_ui_element_target.as_ref());
    inspector.set_is_node_instance(snapshot.selected_is_node_instance);
    inspector.set_node_asset_name(SharedString::from(
        snapshot.selected_node_asset_path.as_deref().unwrap_or(""),
    ));
    inspector.set_component_options(vec_model(
        component_options(snapshot, &view.component_filter)
            .into_iter()
            .map(Into::into)
            .collect(),
    ));
    inspector.set_component_picker_message(SharedString::from(component_picker_message(snapshot)));
    inspector.set_component_picker_needs_build(component_picker_needs_build(snapshot));
    inspector.set_reference_options(vec_model(
        reference_options(
            snapshot,
            &view.reference.kind,
            &view.reference.asset_kind,
            &view.reference.tree.filter,
            &view.reference.tree.collapsed,
        )
        .into_iter()
        .map(Into::into)
        .collect(),
    ));
}

/// Push the inspector rows while preserving the contract's backing model handle.
///
/// The first sync against a contract installs a persistent [`VecModel`]; every
/// later sync reuses that same model so a same-length refresh updates rows in
/// place (via [`replace_model_rows`]) instead of recreating the `ModelRc`. That
/// keeps the `ListView` delegates — and thus keyboard focus on the field being
/// edited — alive across the inspector refresh that follows each commit. The
/// model still rebuilds wholesale on a length change (selection change, fold
/// toggle, add/remove component), where dropping focus is expected.
///
/// Each window (the main one plus every floating panel window) carries its own
/// copy of the contract global and so its own model, installed lazily on its
/// first sync — this needs no per-window bookkeeping.
fn set_inspector_rows_preserving(inspector: &InspectorContract, rows: Vec<InspectorRow>) {
    let current = inspector.get_inspector_rows();
    if let Some(model) = current.as_any().downcast_ref::<VecModel<InspectorRow>>() {
        replace_model_rows(model, rows);
    } else {
        inspector.set_inspector_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    }
}
