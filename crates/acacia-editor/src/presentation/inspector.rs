mod array;
mod panel;
pub use array::ArrayActions;
mod target;
pub use panel::{InspectorPanel, component_gui_row_key, shown_component_editor_guis};
pub use target::InspectorTarget;
pub(crate) use target::inspected_node_ids;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldFeedback {
    pub stamp: String,
    pub message: String,
}

impl FieldFeedback {
    /// Show `result` against the row `stamp`: only a failure is an error. An
    /// edit that changed nothing, such as the value the field already held,
    /// did not fail, and clears what an earlier failure showed.
    pub fn record(&mut self, stamp: &str, result: &crate::session::EditorCommandResult) {
        use crate::session::EditorCommandStatus;
        *self = match result.status {
            EditorCommandStatus::Failed => Self {
                stamp: stamp.to_owned(),
                message: result.message.clone(),
            },
            EditorCommandStatus::Succeeded | EditorCommandStatus::NoOp => Self::default(),
        };
    }
}

use super::assets::{asset_kind_icon, asset_object_label};
use super::options::entity_label;
use crate::state::{
    AssetEntry, EditorPanelSnapshot, FieldHints, InspectorField, InspectorSection, MIXED_FIELD_VALUE, Node,
    SectionKind, foldout_key, is_transform_group,
};
use acacia_editor_theme::Rgba8;
use std::collections::HashSet;
use std::sync::Arc;
mod rgba;
pub use rgba::parse_swatch_color;
use rgba::{color_channel_parts, rgba_row};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectorRow {
    /// What the row edits, never what it shows: unlike `stamp` it holds while
    /// the value changes, so a frontend keys the row's element by it.
    pub key: String,
    pub stamp: String,
    pub group: String,
    pub name: String,
    pub value: String,
    pub editable: bool,
    pub field_key: String,
    pub component: String,
    pub editor_kind: String,
    pub script: bool,
    pub variants: Vec<String>,
    pub option_values: Vec<String>,
    pub value_x: String,
    pub value_y: String,
    pub value_z: String,
    pub value_w: String,
    pub field_key_x: String,
    pub field_key_y: String,
    pub field_key_z: String,
    pub field_key_w: String,
    pub swatch_color: Rgba8,
    pub raw_value: String,
    pub selected_index: i32,
    pub is_overridden: bool,
    pub revert_value: String,
    pub is_modified: bool,
    pub collapsed: bool,
    pub is_removable: bool,
    pub enabled: bool,
    pub enableable: bool,
    pub array_index: i32,
    pub fixed_size: bool,
    pub asset_type: String,
    pub icon_token: String,
    /// A section header's icon, a project asset path; empty shows the default
    /// icon.
    pub icon_path: String,
    /// A section header's documentation page, an absolute http(s) URL; empty
    /// when the component names none.
    pub help_url: String,
    /// What the field's descriptor attributes ask of the row.
    pub hints: FieldHints,
    /// What a diagnostic says about the field the row edits, such as an
    /// importer refusing its value; empty without one.
    pub diagnostic: String,
    /// On a section header, why the role the Hierarchy is viewed as does not
    /// load the section.
    pub outside_role: Option<String>,
}

pub fn is_internal_node_section(section: &InspectorSection) -> bool {
    section.kind == SectionKind::Intrinsic
        && !section.fields.is_empty()
        && section.fields.iter().all(is_internal_node_field)
}

pub fn inspector_section_rows(section: &InspectorSection, options: &InspectorOptions<'_>) -> Vec<InspectorRow> {
    inspector_section_rows_for_mode(section, options, false)
}

pub fn inspector_section_rows_for_mode(
    section: &InspectorSection,
    options: &InspectorOptions<'_>,
    include_internal: bool,
) -> Vec<InspectorRow> {
    if is_internal_node_section(section) && !include_internal {
        return Vec::new();
    }
    let mut rows = vec![section_header_row(section)];
    if !section.collapsed {
        let fields = section
            .fields
            .iter()
            .filter(|field| include_internal || !is_internal_node_field(field))
            .collect::<Vec<_>>();
        let mut emitted_color_prefixes = HashSet::new();
        let mut open: &[String] = &[];
        for field in fields.iter().copied() {
            let path = field.hints.foldout.as_slice();
            if path != open {
                let kept = open.iter().zip(path).take_while(|(a, b)| a == b).count();
                for depth in kept + 1..=path.len() {
                    if !folded_within(section, &path[..depth - 1]) {
                        rows.push(foldout_header_row(section, &path[..depth]));
                    }
                }
                open = path;
            }
            if folded_within(section, path) {
                continue;
            }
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

/// The asset/node lists a reference row resolves against. The searchable picker
/// itself reads `reference_options` from the bridge; these borrowed slices only
/// resolve a stored UUID to its display label (and detect bare asset references)
/// while building each row, without an extra allocation.
pub struct InspectorOptions<'a> {
    pub assets: &'a [AssetEntry],
    pub nodes: &'a [Arc<Node>],
}

impl<'a> InspectorOptions<'a> {
    pub fn from_snapshot(snapshot: &'a EditorPanelSnapshot) -> Self {
        Self {
            assets: &snapshot.assets,
            nodes: &snapshot.nodes,
        }
    }
}

pub fn inspector_row(field: &InspectorField, options: &InspectorOptions) -> InspectorRow {
    let variants = field
        .enum_variants
        .iter()
        .map(|variant| String::from(variant.as_str()))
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
    // the selected option; the color editor derives a swatch preview. A
    // number row carries its full-precision number in `raw_value`, which its
    // shown value may round; every other kind leaves it empty.
    let mut value = String::from(field.value.as_str());
    let mut raw_value = field.raw_value.clone();
    let mut swatch_color = Rgba8::new(0, 0, 0, 0);
    let mut values = split_scalar_values(&field.value);

    match field.editor_kind.as_str() {
        "color" => {
            swatch_color = parse_swatch_color(&field.value);
            editor_kind = "rgba".to_string();
            if values.len() == 3 {
                // A 3-component color implies an opaque alpha. The RGBA row
                // renders each channel string verbatim, so the synthesized
                // channel must adopt the sibling channels' decimal precision to
                // read identically. Commit re-parses every channel as a float,
                // so this precision is display-only and round-trips unchanged.
                let decimals = values[0].split_once('.').map_or(0, |(_, frac)| frac.len());
                values.push(format!("{:.*}", decimals, 1.0));
            }
        }
        "asset" => {
            if field.value == MIXED_FIELD_VALUE {
                raw_value.clear();
                value = MIXED_FIELD_VALUE.to_string();
            } else {
                raw_value = String::from(field.value.as_str());
                value = asset_reference_label(options.assets, &field.value);
            }
        }
        "node" => {
            if field.value == MIXED_FIELD_VALUE {
                raw_value.clear();
                value = MIXED_FIELD_VALUE.to_string();
            } else {
                raw_value = String::from(field.value.as_str());
                value = resolve_reference_label(
                    &field.value,
                    options.nodes.iter().map(|node| (node.id.as_str(), &**node)),
                    entity_label,
                );
            }
        }
        "flags" => {
            if field.value == MIXED_FIELD_VALUE {
                raw_value.clear();
                value = MIXED_FIELD_VALUE.to_string();
            } else {
                // A layer-mask row carries the raw mask in `value` and its 32 layer
                // names in `variants`; surface the raw mask through `raw_value` (so
                // the checklist popup can decode which bits are set) and show the
                // decoded summary in `value`.
                let mask = field.value.trim().parse::<u32>().unwrap_or(0);
                raw_value = mask.to_string();
                value = crate::state::format_layer_mask_summary(mask, &field.enum_variants);
            }
        }
        _ => {}
    }

    if !matches!(field.editor_kind.as_str(), "asset" | "node" | "flags")
        && field.group != "Asset"
        && !field.field_key.starts_with('/')
        && !field.value.is_empty()
        && let Some(index) = options.assets.iter().position(|asset| asset.id == field.value)
    {
        raw_value = String::from(field.value.as_str());
        value = asset_object_label(&options.assets[index]);
        editor_kind = "asset".to_string();
    }

    // A 3D node's Position/Scale rows arrive with the default "text" kind and
    // the 3-channel vec3 shape; upgrade them to the multi-channel widget here.
    // Rotation arrives pre-tagged "euler" from node_model.rs (it stores a
    // quaternion but edits as Euler degrees, so it needs no channel-count
    // upgrade). A 2D node's rows already carry their native kind ("vec2"
    // position/scale; a scalar "text" rotation in radians) and a 2/1-channel
    // value, so they are left untouched — the channel count is the
    // discriminator that keeps the 3D upgrade off the 2D shape.
    if field.editor_kind == "text"
        && is_transform_group(&field.group)
        && matches!(field.field_key.as_str(), "position" | "scale")
        && values.len() >= 3
    {
        editor_kind = "vec3".to_string();
    }

    values.resize(4, String::new());

    // Classify the accepted asset kind into a Heroicon token so the reference
    // field's leading glyph reads as the slot's kind. An any-asset slot (no
    // expected kind) leaves this empty and the field falls back to `folder`.
    let icon_token = match (field.editor_kind.as_str(), field.asset_type.as_deref()) {
        ("asset", Some(kind)) if !kind.is_empty() => String::from(asset_kind_icon(kind)),
        _ => String::new(),
    };

    InspectorRow {
        key: String::new(),
        stamp: String::new(),
        group: String::from(field.group.as_str()),
        name: String::from(field.name.as_str()),
        value,
        editable: field.editable,
        field_key: String::from(field.field_key.as_str()),
        component: String::from(field.component.as_str()),
        editor_kind: String::from(editor_kind.as_str()),
        script: field.is_script,
        variants,
        option_values: field
            .option_values
            .iter()
            .map(|value| String::from(value.as_str()))
            .collect(),
        value_x: String::from(values[0].as_str()),
        value_y: String::from(values[1].as_str()),
        value_z: String::from(values[2].as_str()),
        value_w: String::from(values[3].as_str()),
        field_key_x: String::from(field.field_key.as_str()),
        field_key_y: String::from(field.field_key.as_str()),
        field_key_z: String::from(field.field_key.as_str()),
        field_key_w: String::from(field.field_key.as_str()),
        swatch_color,
        raw_value,
        selected_index,
        is_overridden: field.is_overridden,
        revert_value: String::from(field.revert_value.as_deref().unwrap_or("")),
        is_modified: false,
        collapsed: false,
        is_removable: false,
        enabled: true,
        enableable: false,
        // Forwarded so the "array-header" row and each expanded element row render
        // their add / move / remove structure-op buttons keyed off this index.
        array_index: field.array_index,
        // Forwarded so fixed-size slot rows (e.g. layer names) suppress the
        // move/remove structure strip while keeping their indexed value widget.
        fixed_size: field.fixed_size,
        // Surfaced so the reference picker, opened from this row, can scope its
        // list to the expected asset kind.
        asset_type: String::from(field.asset_type.as_deref().unwrap_or("")),
        icon_token,
        icon_path: String::new(),
        help_url: String::new(),
        hints: field.hints.clone(),
        diagnostic: String::new(),
        outside_role: None,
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
pub fn section_header_row(section: &InspectorSection) -> InspectorRow {
    InspectorRow {
        key: String::new(),
        stamp: String::new(),
        group: String::from(section.title.as_str()),
        name: String::new(),
        value: String::new(),
        editable: false,
        field_key: String::from(section.fold_key.as_str()),
        component: String::from(section.component.as_str()),
        editor_kind: String::from("section-header"),
        script: matches!(section.kind, SectionKind::Script),
        variants: Vec::new(),
        option_values: Vec::new(),
        value_x: String::new(),
        value_y: String::new(),
        value_z: String::new(),
        value_w: String::new(),
        field_key_x: String::new(),
        field_key_y: String::new(),
        field_key_z: String::new(),
        field_key_w: String::new(),
        swatch_color: Rgba8::new(0, 0, 0, 0),
        raw_value: String::new(),
        selected_index: -1,
        is_overridden: false,
        revert_value: String::new(),
        is_modified: section.is_modified,
        collapsed: section.collapsed,
        is_removable: section.is_removable,
        enabled: section.enabled,
        enableable: section.enableable,
        // Section headers are not array elements.
        array_index: -1,
        fixed_size: false,
        // Section headers are not asset references.
        asset_type: String::new(),
        icon_token: String::new(),
        icon_path: String::from(section.icon.as_deref().unwrap_or("")),
        help_url: String::from(section.help_url.as_deref().unwrap_or("")),
        hints: FieldHints::default(),
        diagnostic: String::new(),
        outside_role: None,
    }
}

/// Whether a collapsed foldout of `section` holds what sits in the foldouts
/// `path`: one of them, or one they sit in.
fn folded_within(section: &InspectorSection, path: &[String]) -> bool {
    section.collapsed_foldouts.iter().any(|folded| path.starts_with(folded))
}

/// Build the pseudo-row that heads `section`'s `Group` foldout at `path`, its
/// label last after those of the foldouts it sits in, which its hints carry.
/// `field_key` carries the foldout's fold key the toggle callback reports.
fn foldout_header_row(section: &InspectorSection, path: &[String]) -> InspectorRow {
    let mut row = blank_inspector_row("group-header");
    row.group = path.last().cloned().unwrap_or_default();
    row.field_key = foldout_key(&section.fold_key, path);
    row.component.clone_from(&section.component);
    row.script = matches!(section.kind, SectionKind::Script);
    row.collapsed = section.collapsed_foldouts.iter().any(|folded| folded == path);
    row.hints.foldout = path.to_vec();
    row
}

pub fn blank_inspector_row(editor_kind: &str) -> InspectorRow {
    InspectorRow {
        key: String::new(),
        stamp: String::new(),
        group: String::new(),
        name: String::new(),
        value: String::new(),
        editable: false,
        field_key: String::new(),
        component: String::new(),
        editor_kind: String::from(editor_kind),
        script: false,
        variants: Vec::new(),
        option_values: Vec::new(),
        value_x: String::new(),
        value_y: String::new(),
        value_z: String::new(),
        value_w: String::new(),
        field_key_x: String::new(),
        field_key_y: String::new(),
        field_key_z: String::new(),
        field_key_w: String::new(),
        swatch_color: Rgba8::new(0, 0, 0, 0),
        raw_value: String::new(),
        selected_index: -1,
        is_overridden: false,
        revert_value: String::new(),
        is_modified: false,
        collapsed: false,
        is_removable: false,
        enabled: true,
        enableable: false,
        array_index: -1,
        fixed_size: false,
        asset_type: String::new(),
        icon_token: String::new(),
        icon_path: String::new(),
        help_url: String::new(),
        hints: FieldHints::default(),
        diagnostic: String::new(),
        outside_role: None,
    }
}

/// The label a stored asset reference shows, however its field is drawn.
pub fn asset_reference_label(assets: &[AssetEntry], id: &str) -> String {
    resolve_reference_label(
        id,
        assets.iter().map(|asset| (asset.id.as_str(), asset)),
        asset_object_label,
    )
}

/// Resolve a stored reference UUID to its display label. An empty id is the
/// unset state and reads "None" (matching the picker's clear entry); when a
/// non-empty id matches no candidate (a dangling or unknown reference) the raw
/// id is surfaced as "missing: \<id\>" so the bare UUID only ever appears in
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

mod edits;
mod renderers;
pub use edits::{array_path_from_field_key, component_array_op_from, layer_mask_bit_set};
