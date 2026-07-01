use std::collections::HashSet;
use std::rc::Rc;

use acacia_editor::state::{
    is_transform_group, AssetEntry, EditorPanelSnapshot, InspectorField, InspectorSection, Node,
    SectionKind,
};
use slint::{Color, Model, ModelRc, SharedString, VecModel};

use crate::dock::projection::replace_model_rows;
use crate::{EditorBridge, InspectorRow};

#[cfg(feature = "editor-package-acacia-ui")]
use super::asset_inspector::css_asset_inspector_rows;
use super::asset_inspector::node_asset_inspector_rows;
use super::assets::asset_object_label;
use super::options::{
    component_options, component_picker_message, entity_label, reference_options,
};
use super::target::{set_inspector_target, UiElementInspectorTarget};
#[cfg(feature = "editor-package-acacia-ui")]
use super::ui_document::ui_document_inspector_rows;
use super::vec_model;

/// Collect a Slint `[string]` model into a set of owned ids.
fn id_set(model: &ModelRc<SharedString>) -> HashSet<String> {
    model.iter().map(|value| value.to_string()).collect()
}

pub(super) fn set_inspector(bridge: &EditorBridge, snapshot: &EditorPanelSnapshot) {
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
            && bridge.get_asset_structure_selected_asset_id().as_str()
                == ui_rows.selected_asset_id.as_str()
            && bridge.get_asset_structure_selected_id().as_str()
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
        if let Some(node_rows) =
            node_asset_inspector_rows(snapshot, bridge.get_asset_structure_selected_id().as_str())
        {
            rows.extend(node_rows);
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        {
            if let Some(css_rows) = css_asset_inspector_rows(
                snapshot,
                bridge.get_asset_structure_selected_id().as_str(),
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
    set_inspector_rows_preserving(bridge, rows);
    bridge.set_selected_node_id(SharedString::from(snapshot.selected_node_id.as_str()));
    bridge.set_selected_node_name(SharedString::from(snapshot.selected_node_name.as_str()));
    bridge.set_inspector_target_id(SharedString::from(snapshot.inspector_target_id.as_str()));
    bridge.set_inspector_selection_count(snapshot.inspector_selection_count as i32);
    bridge.set_inspector_locked(snapshot.inspector_locked);
    bridge.set_inspector_debug(snapshot.inspector_debug);
    set_inspector_target(bridge, snapshot, focused_ui_element_target.as_ref());
    bridge.set_is_node_instance(snapshot.selected_is_node_instance);
    bridge.set_node_asset_name(SharedString::from(
        snapshot.selected_node_asset_path.as_deref().unwrap_or(""),
    ));
    bridge.set_component_options(vec_model(component_options(
        snapshot,
        bridge.get_component_filter().as_str(),
    )));
    bridge.set_component_picker_message(SharedString::from(component_picker_message(snapshot)));
    let collapsed = id_set(&bridge.get_reference_collapsed_folders());
    bridge.set_reference_options(vec_model(reference_options(
        snapshot,
        bridge.get_reference_kind().as_str(),
        bridge.get_reference_asset_kind().as_str(),
        bridge.get_reference_filter().as_str(),
        &collapsed,
    )));
}

/// Push the inspector rows while preserving the bridge's backing model handle.
///
/// The first sync against a bridge installs a persistent [`VecModel`]; every
/// later sync reuses that same model so a same-length refresh updates rows in
/// place (via [`replace_model_rows`]) instead of recreating the `ModelRc`. That
/// keeps the `ListView` delegates — and thus keyboard focus on the field being
/// edited — alive across the inspector refresh that follows each commit. The
/// model still rebuilds wholesale on a length change (selection change, fold
/// toggle, add/remove component), where dropping focus is expected.
///
/// Each bridge (the main window plus every floating panel window) owns its own
/// model, installed lazily on its first sync — so this needs no per-window
/// bookkeeping.
fn set_inspector_rows_preserving(bridge: &EditorBridge, rows: Vec<InspectorRow>) {
    let current = bridge.get_inspector_rows();
    if let Some(model) = current.as_any().downcast_ref::<VecModel<InspectorRow>>() {
        replace_model_rows(model, rows);
    } else {
        bridge.set_inspector_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    }
}

fn is_internal_node_section(section: &InspectorSection) -> bool {
    section.kind == SectionKind::Intrinsic
        && !section.fields.is_empty()
        && section.fields.iter().all(is_internal_node_field)
}

#[cfg(test)]
pub(super) fn inspector_section_rows(
    section: &InspectorSection,
    options: &InspectorOptions<'_>,
) -> Vec<InspectorRow> {
    inspector_section_rows_for_mode(section, options, false)
}

pub(super) fn inspector_section_rows_for_mode(
    section: &InspectorSection,
    options: &InspectorOptions<'_>,
    include_internal: bool,
) -> Vec<InspectorRow> {
    if is_internal_node_section(section) {
        if !include_internal {
            return Vec::new();
        }
    }
    let mut rows = vec![section_header_row(section)];
    if !section.collapsed {
        let fields = section
            .fields
            .iter()
            .filter(|field| include_internal || !is_internal_node_field(field))
            .collect::<Vec<_>>();
        let mut emitted_color_prefixes = HashSet::new();
        for field in fields.iter().copied() {
            if let Some((prefix, _)) = color_channel_parts(&field.name) {
                if emitted_color_prefixes.insert(prefix.to_string()) {
                    if let Some(row) = rgba_row(prefix, &fields) {
                        rows.push(row);
                        continue;
                    }
                } else {
                    continue;
                }
            }
            rows.push(inspector_row(field, options));
        }
    }
    rows
}

fn is_internal_node_field(field: &InspectorField) -> bool {
    field.group == "Node"
}

fn color_channel_parts(name: &str) -> Option<(&str, char)> {
    let (prefix, channel) = name.split_at(name.len().checked_sub(1)?);
    let channel = channel.chars().next()?;
    if prefix.is_empty() || !matches!(channel, 'R' | 'G' | 'B' | 'A') {
        return None;
    }
    Some((prefix, channel))
}

fn find_color_channel<'a>(
    fields: &'a [&'a InspectorField],
    prefix: &str,
    channel: char,
) -> Option<&'a InspectorField> {
    fields.iter().copied().find(|field| {
        color_channel_parts(&field.name)
            .map(|(candidate, candidate_channel)| {
                candidate == prefix && candidate_channel == channel
            })
            .unwrap_or(false)
    })
}

fn rgba_row(prefix: &str, fields: &[&InspectorField]) -> Option<InspectorRow> {
    let r = find_color_channel(fields, prefix, 'R')?;
    let g = find_color_channel(fields, prefix, 'G')?;
    let b = find_color_channel(fields, prefix, 'B')?;
    let a = find_color_channel(fields, prefix, 'A')?;
    let value = format!("{}, {}, {}, {}", r.value, g.value, b.value, a.value);
    let editable = r.editable && g.editable && b.editable && a.editable;
    Some(InspectorRow {
        group: SharedString::from(r.group.as_str()),
        name: SharedString::from(prefix),
        value: SharedString::from(value.as_str()),
        editable,
        field_key: SharedString::from(r.field_key.as_str()),
        component: SharedString::from(r.component.as_str()),
        editor_kind: SharedString::from("rgba"),
        script: r.is_script,
        variants: vec_model(Vec::new()),
        value_x: SharedString::from(r.value.as_str()),
        value_y: SharedString::from(g.value.as_str()),
        value_z: SharedString::from(b.value.as_str()),
        value_w: SharedString::from(a.value.as_str()),
        field_key_x: SharedString::from(r.field_key.as_str()),
        field_key_y: SharedString::from(g.field_key.as_str()),
        field_key_z: SharedString::from(b.field_key.as_str()),
        field_key_w: SharedString::from(a.field_key.as_str()),
        swatch_color: rgba_swatch(&r.value, &g.value, &b.value, &a.value),
        raw_value: SharedString::new(),
        selected_index: -1,
        is_overridden: r.is_overridden || g.is_overridden || b.is_overridden || a.is_overridden,
        revert_value: SharedString::new(),
        is_modified: false,
        collapsed: false,
        is_removable: false,
        enabled: true,
        // A merged packed-RGBA row is never an array element.
        array_index: -1,
        fixed_size: false,
        // A packed-RGBA row is never an asset reference.
        asset_type: SharedString::new(),
    })
}

/// The asset/node lists a reference row resolves against. The searchable picker
/// itself reads `reference_options` from the bridge; these borrowed slices only
/// resolve a stored UUID to its display label (and detect bare asset references)
/// while building each row, without an extra allocation.
pub(super) struct InspectorOptions<'a> {
    pub(super) assets: &'a [AssetEntry],
    pub(super) nodes: &'a [Node],
}

impl<'a> InspectorOptions<'a> {
    pub(super) fn from_snapshot(snapshot: &'a EditorPanelSnapshot) -> Self {
        Self {
            assets: &snapshot.assets,
            nodes: &snapshot.nodes,
        }
    }
}

/// Parse a "r, g, b[, a]" color field into a Slint color. Components are 0..1
/// floats split on commas or whitespace; a 3-component value implies alpha 1.0.
/// Empty or malformed input yields a fully transparent color so a broken value
/// is visibly distinct from an opaque one rather than silently wrong.
pub(super) fn parse_swatch_color(value: &str) -> Color {
    let parts = value
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>();
    if parts.len() != 3 && parts.len() != 4 {
        return Color::from_argb_u8(0, 0, 0, 0);
    }
    let mut channels = [0.0_f32; 4];
    channels[3] = 1.0;
    for (slot, part) in channels.iter_mut().zip(parts.iter()) {
        match part.trim().parse::<f32>() {
            Ok(parsed) => *slot = parsed,
            Err(_) => return Color::from_argb_u8(0, 0, 0, 0),
        }
    }
    Color::from_argb_f32(channels[3], channels[0], channels[1], channels[2])
}

fn rgba_swatch(r: &str, g: &str, b: &str, a: &str) -> Color {
    parse_swatch_color(&format!("{r}, {g}, {b}, {a}"))
}

pub(super) fn inspector_row(field: &InspectorField, options: &InspectorOptions) -> InspectorRow {
    let variants = field
        .enum_variants
        .iter()
        .map(|variant| SharedString::from(variant.as_str()))
        .collect::<Vec<_>>();
    let mut editor_kind = field.editor_kind.clone();
    // Enum rows highlight the selected variant by index; reference rows use
    // `raw_value` instead, so this stays -1 for them.
    let selected_index = field
        .enum_variants
        .iter()
        .position(|variant| variant == &field.value)
        .map(|index| index as i32)
        .unwrap_or(-1);

    // Reference editors override the displayed value (UUID -> human label) and
    // carry the raw UUID in `raw_value` so the searchable picker can highlight
    // the selected option; the color editor derives a swatch preview. Every
    // other kind keeps the raw value with an empty `raw_value`.
    let mut value = SharedString::from(field.value.as_str());
    let mut raw_value = SharedString::new();
    let mut swatch_color = Color::from_argb_u8(0, 0, 0, 0);
    let mut values = split_scalar_values(&field.value);

    match field.editor_kind.as_str() {
        "color" => {
            swatch_color = parse_swatch_color(&field.value);
            editor_kind = "rgba".to_string();
            if values.len() == 3 {
                values.push("1".to_string());
            }
        }
        "asset" => {
            raw_value = SharedString::from(field.value.as_str());
            value = SharedString::from(resolve_reference_label(
                &field.value,
                options
                    .assets
                    .iter()
                    .map(|asset| (asset.id.as_str(), asset)),
                asset_object_label,
            ));
        }
        "node" => {
            raw_value = SharedString::from(field.value.as_str());
            value = SharedString::from(resolve_reference_label(
                &field.value,
                options.nodes.iter().map(|node| (node.id.as_str(), node)),
                entity_label,
            ));
        }
        "flags" => {
            // A layer-mask row carries the raw mask in `value` and its 32 layer
            // names in `variants`; surface the raw mask through `raw_value` (so
            // the checklist popup can decode which bits are set) and show the
            // decoded summary in `value`.
            let mask = field.value.trim().parse::<u32>().unwrap_or(0);
            raw_value = SharedString::from(mask.to_string());
            value = SharedString::from(acacia_editor::state::format_layer_mask_summary(
                mask,
                &field.enum_variants,
            ));
        }
        _ => {}
    }

    if !matches!(field.editor_kind.as_str(), "asset" | "node" | "flags")
        && field.group != "Asset"
        && !field.value.is_empty()
    {
        if let Some(index) = options
            .assets
            .iter()
            .position(|asset| asset.id == field.value)
        {
            raw_value = SharedString::from(field.value.as_str());
            value = SharedString::from(asset_object_label(&options.assets[index]));
            editor_kind = "asset".to_string();
        }
    }

    // A 3D node's Transform rows arrive with the default "text" kind and the
    // 3D channel shape (vec3 position/scale, quat rotation); upgrade them to the
    // multi-channel widgets here. A 2D node's rows already carry their native
    // kind ("vec2" position/scale; a scalar "text" rotation in radians) and a
    // 2/1-channel value, so they are left untouched — the channel count is the
    // discriminator that keeps the 3D upgrade off the 2D shape.
    if field.editor_kind == "text" && is_transform_group(&field.group) {
        if matches!(field.field_key.as_str(), "position" | "scale") && values.len() >= 3 {
            editor_kind = "vec3".to_string();
        } else if field.field_key == "rotation" && values.len() >= 4 {
            editor_kind = "quat".to_string();
        }
    }

    values.resize(4, String::new());

    InspectorRow {
        group: SharedString::from(field.group.as_str()),
        name: SharedString::from(field.name.as_str()),
        value,
        editable: field.editable,
        field_key: SharedString::from(field.field_key.as_str()),
        component: SharedString::from(field.component.as_str()),
        editor_kind: SharedString::from(editor_kind.as_str()),
        script: field.is_script,
        variants: vec_model(variants),
        value_x: SharedString::from(values[0].as_str()),
        value_y: SharedString::from(values[1].as_str()),
        value_z: SharedString::from(values[2].as_str()),
        value_w: SharedString::from(values[3].as_str()),
        field_key_x: SharedString::from(field.field_key.as_str()),
        field_key_y: SharedString::from(field.field_key.as_str()),
        field_key_z: SharedString::from(field.field_key.as_str()),
        field_key_w: SharedString::from(field.field_key.as_str()),
        swatch_color,
        raw_value,
        selected_index,
        is_overridden: field.is_overridden,
        revert_value: SharedString::from(field.revert_value.as_deref().unwrap_or("")),
        is_modified: false,
        collapsed: false,
        is_removable: false,
        enabled: true,
        // Forwarded so the "array-header" row and each expanded element row render
        // their add / move / remove structure-op buttons keyed off this index.
        array_index: field.array_index,
        // Forwarded so fixed-size slot rows (e.g. layer names) suppress the
        // move/remove structure strip while keeping their indexed value widget.
        fixed_size: field.fixed_size,
        // Surfaced so the reference picker, opened from this row, can scope its
        // list to the expected asset kind.
        asset_type: SharedString::from(field.asset_type.as_deref().unwrap_or("")),
    }
}

fn split_scalar_values(value: &str) -> Vec<String> {
    value
        .split([',', ' '])
        .filter_map(|part| {
            let trimmed = part.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        })
        .collect()
}

/// Build the pseudo-row that renders a collapsible section header. `field_key`
/// carries the section fold key the toggle callback reports.
pub(super) fn section_header_row(section: &InspectorSection) -> InspectorRow {
    InspectorRow {
        group: SharedString::from(section.title.as_str()),
        name: SharedString::new(),
        value: SharedString::new(),
        editable: false,
        field_key: SharedString::from(section.fold_key.as_str()),
        component: SharedString::from(section.component.as_str()),
        editor_kind: SharedString::from("section-header"),
        script: matches!(section.kind, SectionKind::Script),
        variants: vec_model(Vec::new()),
        value_x: SharedString::new(),
        value_y: SharedString::new(),
        value_z: SharedString::new(),
        value_w: SharedString::new(),
        field_key_x: SharedString::new(),
        field_key_y: SharedString::new(),
        field_key_z: SharedString::new(),
        field_key_w: SharedString::new(),
        swatch_color: Color::from_argb_u8(0, 0, 0, 0),
        raw_value: SharedString::new(),
        selected_index: -1,
        is_overridden: false,
        revert_value: SharedString::new(),
        is_modified: section.is_modified,
        collapsed: section.collapsed,
        is_removable: section.is_removable,
        enabled: section.enabled,
        // Section headers are not array elements.
        array_index: -1,
        fixed_size: false,
        // Section headers are not asset references.
        asset_type: SharedString::new(),
    }
}

pub(super) fn blank_inspector_row(editor_kind: &str) -> InspectorRow {
    InspectorRow {
        group: SharedString::new(),
        name: SharedString::new(),
        value: SharedString::new(),
        editable: false,
        field_key: SharedString::new(),
        component: SharedString::new(),
        editor_kind: SharedString::from(editor_kind),
        script: false,
        variants: vec_model(Vec::new()),
        value_x: SharedString::new(),
        value_y: SharedString::new(),
        value_z: SharedString::new(),
        value_w: SharedString::new(),
        field_key_x: SharedString::new(),
        field_key_y: SharedString::new(),
        field_key_z: SharedString::new(),
        field_key_w: SharedString::new(),
        swatch_color: Color::from_argb_u8(0, 0, 0, 0),
        raw_value: SharedString::new(),
        selected_index: -1,
        is_overridden: false,
        revert_value: SharedString::new(),
        is_modified: false,
        collapsed: false,
        is_removable: false,
        enabled: true,
        array_index: -1,
        fixed_size: false,
        asset_type: SharedString::new(),
    }
}

/// Resolve a stored reference UUID to its display label. An empty id is the
/// unset state and reads "None" (matching the picker's clear entry); when a
/// non-empty id matches no candidate (a dangling or unknown reference) the raw
/// id is surfaced as "missing: <id>" so the bare UUID only ever appears in
/// this exception path.
fn resolve_reference_label<'a, T: 'a>(
    id: &str,
    candidates: impl Iterator<Item = (&'a str, &'a T)>,
    label: impl Fn(&T) -> String,
) -> String {
    if id.is_empty() {
        return "None".to_string();
    }
    for (candidate_id, item) in candidates {
        if candidate_id == id {
            return label(item);
        }
    }
    format!("missing: {id}")
}
