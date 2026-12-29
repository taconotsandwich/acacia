use super::{
    InspectorOptions, InspectorRow, InspectorTarget, blank_inspector_row, inspected_node_ids,
    inspector_section_rows_for_mode, is_internal_node_section,
};
use crate::presentation::asset_inspector::node_asset_inspector_rows;
use crate::presentation::{AssetElementSelection, asset_structure::AssetStructurePanel};
use crate::session::{ComponentEditorGui, DefaultFields};
use crate::state::{EditorPanelSnapshot, InspectorSection, SectionKind, component_descriptor_matches_name};
use acacia_node::file::component_storage_key;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectorPanel {
    pub rows: Vec<InspectorRow>,
    pub target: InspectorTarget,
    pub asset_selection: AssetElementSelection,
    pub asset_collapsed: bool,
}

impl InspectorPanel {
    pub fn from_snapshot(snapshot: &EditorPanelSnapshot, structure: &AssetStructurePanel) -> Self {
        let options = InspectorOptions::from_snapshot(snapshot);
        let selected_structure_id = if structure.asset_id == snapshot.inspector_target_id {
            structure.selected_id.as_str()
        } else {
            ""
        };
        let detail = crate::package::asset_inspectors()
            .into_iter()
            .find_map(|provider| (provider.rows)(snapshot, structure));
        let focused = detail.as_ref().is_some_and(|rows| rows.focused);
        let mut panel = Self {
            rows: Vec::new(),
            target: InspectorTarget::from_snapshot(snapshot, selected_structure_id),
            asset_selection: AssetElementSelection::default(),
            asset_collapsed: false,
        };
        if !focused {
            for provider in crate::package::asset_structures() {
                panel
                    .rows
                    .extend((provider.inspector_rows)(snapshot, selected_structure_id));
            }
            for section in snapshot
                .inspector_sections
                .iter()
                .filter(|section| snapshot.inspector_debug || !is_internal_node_section(section))
            {
                let mut rows = rows_with_drawers(
                    snapshot,
                    section,
                    inspector_section_rows_for_mode(section, &options, snapshot.inspector_debug),
                );
                if let Some(header) = rows.first_mut() {
                    header.outside_role = section_outside_role(snapshot, section);
                }
                match section_gui(snapshot, section) {
                    Some(gui) => panel.rows.extend(rows_with_gui(section, gui, rows)),
                    None => panel.rows.extend(rows),
                }
            }
            if let Some(rows) = node_asset_inspector_rows(snapshot, selected_structure_id) {
                panel.rows.extend(rows);
            }
        }
        if let Some(detail) = detail {
            if let Some(target) = detail.target {
                panel.target = target;
            }
            panel.asset_selection = detail.selection;
            panel.asset_collapsed = detail.collapsed;
            panel.rows.extend(detail.rows);
        }
        let target_ids: &[String] =
            if snapshot.inspector_target_type == "node" && snapshot.inspector_selection_count > 1 {
                &snapshot.selected_node_ids
            } else {
                &[]
            };
        panel.target.stamp = serde_json::to_string(&(
            &snapshot.project_path,
            &snapshot.world_document_path,
            &snapshot.inspector_target_id,
            target_ids,
            &panel.target.id,
            &panel.target.target_type,
            &panel.target.name,
            &panel.target.asset_labels,
        ))
        .expect("inspector target identity contains only serializable values");
        panel.rows.push(blank_inspector_row("inspector-actions"));
        let mut repeats = HashMap::new();
        for (index, row) in panel.rows.iter_mut().enumerate() {
            super::renderers::resolve_camera_renderer_row(snapshot, row);
            if panel.target.target_type == "asset" {
                row.diagnostic = asset_field_diagnostic(snapshot, &panel.target.id, &row.field_key);
            }
            // The key leaves out everything an edit changes, the kind too: a
            // value naming an asset turns a text row into an asset row. Rows
            // that edit the same thing count in order, so every key is unique.
            let identity = serde_json::to_string(&(
                &snapshot.project_path,
                &snapshot.world_document_path,
                &snapshot.inspector_target_id,
                &panel.target.id,
                &panel.target.target_type,
                &row.group,
                &row.component,
                &row.field_key,
                row.script,
                row.array_index,
            ))
            .expect("inspector row key contains only serializable values");
            let repeat = repeats.entry(identity.clone()).or_insert(0usize);
            row.key = format!("{identity}#{repeat}");
            *repeat += 1;
            if row.editor_kind == COMPONENT_GUI_ROW {
                row.key = component_gui_row_key(&row.field_key);
            }
            row.stamp = serde_json::to_string(&(
                &snapshot.project_path,
                &snapshot.world_document_path,
                &snapshot.inspector_target_id,
                target_ids,
                &panel.target.id,
                &panel.target.target_type,
                (&row.group, &row.name, index),
                &row.component,
                &row.field_key,
                &row.editor_kind,
                row.script,
                &row.raw_value,
                &row.value,
                (&row.value_x, &row.value_y, &row.value_z, &row.value_w),
            ))
            .expect("inspector row identity contains only serializable values");
        }
        panel
    }
}

/// Why the role the Hierarchy is viewed as does not load `section` of any
/// node the Inspector shows, as the first of them has it: it does not load the
/// node, or not this component. A script's own attributes say where it runs,
/// so only its node takes it out.
fn section_outside_role(snapshot: &EditorPanelSnapshot, section: &InspectorSection) -> Option<String> {
    let outside = snapshot.outside_role.as_deref()?;
    let key = (section.kind == SectionKind::Component)
        .then(|| {
            snapshot
                .component_descriptors
                .iter()
                .find(|descriptor| component_descriptor_matches_name(descriptor, &section.component))
        })
        .flatten()
        .map(|descriptor| component_storage_key(descriptor.id));
    let reasons = inspected_node_ids(snapshot)
        .into_iter()
        .map(|node| outside.node(node).or_else(|| outside.component(node, key.as_deref()?)))
        .collect::<Option<Vec<_>>>()?;
    reasons.first().map(|reason| (*reason).to_owned())
}

/// What a diagnostic of the asset `asset_id` says about its field
/// `field_key`, or nothing.
fn asset_field_diagnostic(snapshot: &EditorPanelSnapshot, asset_id: &str, field_key: &str) -> String {
    snapshot
        .diagnostics
        .iter()
        .find(|diagnostic| {
            !field_key.is_empty()
                && diagnostic.asset_id() == Some(asset_id)
                && diagnostic.asset_field() == Some(field_key)
        })
        .map(|diagnostic| diagnostic.message.clone())
        .unwrap_or_default()
}

/// The key of the row that shows the GUI a component editor or a field
/// drawer built for the section `section_id` names, so a frontend finds the
/// row to show it in.
pub fn component_gui_row_key(section_id: &str) -> String {
    format!("component-gui:{section_id}")
}

/// The kind of the row that shows a component editor's or a field drawer's
/// GUI.
const COMPONENT_GUI_ROW: &str = "component-gui";

/// The GUIs component editors and field drawers built that the Inspector
/// shows: those that loaded a document, while it shows the nodes they were
/// built for. Several nodes show only the GUIs of editors and drawers that
/// opt in to multi-edit, since only those get sections for them.
pub fn shown_component_editor_guis(snapshot: &EditorPanelSnapshot) -> impl Iterator<Item = &ComponentEditorGui> {
    let node = snapshot.inspector_target_type == "node";
    let shown = super::inspected_node_ids(snapshot);
    snapshot
        .component_editor_guis
        .iter()
        .filter(move |gui| node && gui.document.is_some() && gui.section.node_ids == shown)
}

/// The shown GUIs built for the component or script `section`: its component
/// editor's, and its field drawers'.
fn section_guis<'a>(
    snapshot: &'a EditorPanelSnapshot,
    section: &'a InspectorSection,
) -> impl Iterator<Item = &'a ComponentEditorGui> {
    let key = match section.kind {
        SectionKind::Script => snapshot
            .script_behaviors
            .iter()
            .find(|behavior| behavior.is_named(&section.component))
            .map(|behavior| behavior.descriptor.key.as_str()),
        SectionKind::Component => snapshot
            .component_descriptors
            .iter()
            .find(|descriptor| component_descriptor_matches_name(descriptor, &section.component))
            .map(|descriptor| descriptor.key.as_str()),
        SectionKind::Intrinsic | SectionKind::Transform => None,
    };
    shown_component_editor_guis(snapshot).filter(move |gui| key.is_some_and(|key| gui.section.component_type == key))
}

/// The shown GUI a component editor built for the component or script `section`.
fn section_gui<'a>(snapshot: &'a EditorPanelSnapshot, section: &'a InspectorSection) -> Option<&'a ComponentEditorGui> {
    section_guis(snapshot, section).find(|gui| gui.section.field.is_none())
}

/// `rows` of `section` with each field a field drawer drew shown by the
/// drawer's GUI: it takes the place of the field's first row, and the
/// field's other rows (an array's elements) go.
fn rows_with_drawers(
    snapshot: &EditorPanelSnapshot,
    section: &InspectorSection,
    rows: Vec<InspectorRow>,
) -> Vec<InspectorRow> {
    let drawn = section_guis(snapshot, section)
        .filter_map(|gui| Some((gui.section.field.as_ref()?.path.as_str(), gui)))
        .collect::<Vec<_>>();
    if drawn.is_empty() {
        return rows;
    }
    let mut placed = HashSet::new();
    let mut shown = Vec::with_capacity(rows.len());
    for row in rows {
        let header = matches!(row.editor_kind.as_str(), "section-header" | "group-header");
        let drawer = drawn
            .iter()
            .find(|(path, _)| !header && shows_field(&row.field_key, path));
        let Some(&(path, gui)) = drawer else {
            shown.push(row);
            continue;
        };
        if placed.insert(path) {
            let mut gui_row = blank_inspector_row(COMPONENT_GUI_ROW);
            gui_row.group = row.group;
            gui_row.name = row.name;
            gui_row.component = row.component;
            gui_row.script = section.kind == SectionKind::Script;
            gui_row.hints = row.hints;
            gui_row.field_key = gui.section.id();
            gui_row.value = gui.document.clone().unwrap_or_default();
            shown.push(gui_row);
        }
    }
    shown
}

/// Whether the row editing `field_key` shows the field at `path` or a part
/// of it.
fn shows_field(field_key: &str, path: &str) -> bool {
    field_key
        .strip_prefix(path)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
}

/// `section`'s rows with `gui` in place of its default rows, which go
/// where the GUI put them. A collapsed section is its header alone.
fn rows_with_gui(section: &InspectorSection, gui: &ComponentEditorGui, rows: Vec<InspectorRow>) -> Vec<InspectorRow> {
    if section.collapsed {
        return rows;
    }
    let mut gui_row = blank_inspector_row(COMPONENT_GUI_ROW);
    gui_row.group.clone_from(&section.title);
    gui_row.component.clone_from(&section.component);
    gui_row.script = section.kind == SectionKind::Script;
    gui_row.field_key = gui.section.id();
    gui_row.value = gui.document.clone().unwrap_or_default();
    let mut rows = rows.into_iter();
    let mut shown = rows.next().into_iter().collect::<Vec<_>>();
    match gui.default_fields {
        None => shown.push(gui_row),
        Some(DefaultFields::AfterDocument) => {
            shown.push(gui_row);
            shown.extend(rows);
        }
        Some(DefaultFields::BeforeDocument) => {
            shown.extend(rows);
            shown.push(gui_row);
        }
    }
    shown
}
