use super::*;
use crate::ReferenceOptionRow;
use acacia_editor::state::{
    AnimationKeyView, AnimationLaneView, AnimationPanelView, InspectorField, SectionKind,
};
use acacia_profiler::{PhaseTimings, SpanRecord, SystemTiming};
use slint::Model;
use std::time::Duration;

fn node(id: &str, name: &str, parent: Option<&str>, order: i32) -> Node {
    Node::new(id, name)
        .with_parent_id(parent.map(str::to_string))
        .with_order(order)
}

fn node_with_scripts(
    id: &str,
    name: &str,
    parent: Option<&str>,
    order: i32,
    scripts: &[&str],
) -> Node {
    let mut node = node(id, name, parent, order);
    for script in scripts {
        node.scripts.insert(
            (*script).to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
    }
    node
}

/// Build an `InspectorOptions` over the given asset/node slices, mirroring
/// what `from_snapshot` produces but without needing a full snapshot.
fn options<'a>(assets: &'a [AssetEntry], nodes: &'a [Node]) -> InspectorOptions<'a> {
    InspectorOptions { assets, nodes }
}

fn ref_field(editor_kind: &str, value: &str) -> InspectorField {
    let mut field = InspectorField::new("TypedSample", "Field", value);
    field.editable = true;
    field.field_key = "field".to_string();
    field.component = "TypedSample".to_string();
    field.editor_kind = editor_kind.to_string();
    field
}

/// An editable "Material" inspector field as editor-core emits them on asset
/// inspection: `group == "Material"`, empty `component`, `editable == true`,
/// and `field_key` equal to the raw TOML key. The empty component is what
/// routes the row's widget to the asset-edit callback for an asset target.
fn material_field(name: &str, key: &str, value: &str, editor_kind: &str) -> InspectorField {
    let mut field = InspectorField::new("Material", name, value);
    field.editable = true;
    field.field_key = key.to_string();
    field.component = String::new();
    field.editor_kind = editor_kind.to_string();
    field
}

/// Flatten a reference-option list into `(label, value)` pairs for assertions.
fn ref_option_pairs(rows: &[ReferenceOptionRow]) -> Vec<(String, String)> {
    rows.iter()
        .map(|row| (row.label.to_string(), row.value.to_string()))
        .collect()
}

/// Flatten a reference-option list into `(label, value, depth, is_folder)`
/// tuples for asserting the tree shape.
fn ref_option_tree(rows: &[ReferenceOptionRow]) -> Vec<(String, String, i32, bool)> {
    rows.iter()
        .map(|row| {
            (
                row.label.to_string(),
                row.value.to_string(),
                row.depth,
                row.is_folder,
            )
        })
        .collect()
}

/// The "fully expanded" collapsed-folder set the picker opens with: empty, so
/// every folder shows its contents.
fn no_collapsed() -> HashSet<String> {
    HashSet::new()
}

mod animation;
mod asset_rows;
mod component_options;
mod hierarchy;
mod hint_dispatch;
mod inspector_rows;
mod models_and_status;
mod profiler;
mod reference_groups;
mod reference_options;
mod ui_documents;
