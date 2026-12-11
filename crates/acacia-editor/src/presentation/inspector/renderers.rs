use acacia_core::{AssetId, AssetReferenceResolution, resolve_asset_reference};

use super::InspectorRow;
use crate::state::{EditorPanelSnapshot, MIXED_FIELD_VALUE, component_descriptor_matches_name};

pub(super) fn resolve_camera_renderer_row(snapshot: &EditorPanelSnapshot, row: &mut InspectorRow) {
    if row.script || row.editor_kind != "asset" || row.field_key != "Renderer" || row.value == MIXED_FIELD_VALUE {
        return;
    }
    let Some(descriptor) = snapshot
        .component_descriptors
        .iter()
        .find(|descriptor| component_descriptor_matches_name(descriptor, &row.component))
    else {
        return;
    };
    let family = match descriptor.key.as_str() {
        "acacia.render2d.Camera2D" => "2D",
        "acacia.render3d.Camera3D" => "3D",
        _ => return,
    };
    let assigned = if row.raw_value.trim().is_empty() {
        None
    } else {
        match row.raw_value.parse::<AssetId>() {
            Ok(id) => (id != AssetId::NIL).then_some(id),
            Err(_) => return,
        }
    };
    if assigned.is_none() {
        row.raw_value.clear();
    }
    let default = snapshot
        .camera_renderer_defaults
        .get(&descriptor.name)
        .map(String::as_str)
        .unwrap_or_default()
        .trim();
    let project = if default.is_empty() {
        None
    } else {
        match default.parse::<AssetId>() {
            Ok(id) => Some(id),
            Err(_) => {
                row.value = "Invalid project renderer".to_string();
                return;
            }
        }
    };
    let expected = format!("AcaciaRendererAsset{family}");
    let asset = |id: AssetId| {
        snapshot.assets.iter().find(|asset| {
            asset.id == id.to_string()
                && asset
                    .data_type_name
                    .as_deref()
                    .is_some_and(|name| name.strip_prefix("Acacia.Engine.").unwrap_or(name) == expected)
        })
    };
    match resolve_asset_reference(assigned, project, |id| asset(id).is_some()) {
        AssetReferenceResolution::Assigned(_) => {}
        AssetReferenceResolution::ProjectDefault(id) => {
            if let Some(asset) = asset(id) {
                row.value = format!("Default (project: {})", asset.name);
            }
        }
        AssetReferenceResolution::BuiltIn => row.value = format!("Default (built-in {family})"),
    }
}
