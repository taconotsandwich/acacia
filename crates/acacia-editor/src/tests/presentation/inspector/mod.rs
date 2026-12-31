use crate::presentation::inspector::*;
use crate::presentation::tests::node;
use crate::state::{AssetEntry, InspectorField, InspectorSection, Node, SectionKind};

/// Build an `InspectorOptions` over the given asset/node slices, mirroring
/// what `from_snapshot` produces but without needing a full snapshot.
fn options<'a>(assets: &'a [AssetEntry], nodes: &'a [std::sync::Arc<Node>]) -> InspectorOptions<'a> {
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

mod asset_structure;
mod colors;
mod feedback;
mod fields;
mod references;
mod renderers;
mod scripts;
