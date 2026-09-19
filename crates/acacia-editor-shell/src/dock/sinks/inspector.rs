use super::target::set_inspector_target;
use super::{vec_model, PanelSurfaces};
use crate::dock::projection::replace_model_rows;
use crate::{InspectorContract, InspectorRow};
use acacia_editor::presentation::asset_structure::AssetStructurePanel;
use acacia_editor::presentation::inspector::InspectorPanel;
use acacia_editor::presentation::options::{
    component_options, component_picker_message, component_picker_needs_build, reference_options,
};
use acacia_editor::state::EditorPanelSnapshot;
use slint::{Model, ModelRc, SharedString, VecModel};
use std::rc::Rc;

pub(super) fn set_inspector(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let bridge = surfaces.bridge();
    let inspector = surfaces.inspector();
    let view = &snapshot.presentation.inspector;
    bridge.set_inspector_field_error_stamp(view.field_feedback.stamp.as_str().into());
    bridge.set_inspector_field_error_message(view.field_feedback.message.as_str().into());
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
    let structure = AssetStructurePanel::from_snapshot(snapshot);
    let panel = InspectorPanel::from_snapshot(snapshot, &structure);
    bridge.set_ui_document_selected_asset_id(panel.ui_selection.asset_id.into());
    bridge.set_ui_document_selected_element_id(panel.ui_selection.element_id.into());
    bridge.set_ui_document_section_collapsed(panel.ui_collapsed);
    set_inspector_rows_preserving(inspector, panel.rows.into_iter().map(Into::into).collect());
    bridge.set_selected_node_id(SharedString::from(snapshot.selected_node_id.as_str()));
    bridge.set_selected_node_name(SharedString::from(snapshot.selected_node_name.as_str()));
    bridge.set_inspector_selection_count(snapshot.inspector_selection_count as i32);
    inspector.set_inspector_locked(snapshot.inspector_locked);
    inspector.set_inspector_debug(snapshot.inspector_debug);
    set_inspector_target(surfaces, panel.target);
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
