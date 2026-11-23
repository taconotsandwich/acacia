use super::super::EditorProjectError;
#[cfg(feature = "editor-package-acacia-animation3d")]
use super::super::animation::animation_clip_inspector_fields;
use super::super::data_inspector::{
    data_inspector_fields, data_kind_label, data_type_name_for_entry,
};
use super::super::material_inspector::material_inspector_fields;
use super::super::paths::asset_name;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::super::timeline::timeline_inspector_fields;
use super::super::video_inspector::video_inspector_fields;
use super::lifecycle_state::{AssetLifecycleScanContext, asset_lifecycle_state};
use crate::data_fields::DataAssetManifest;
use crate::state::{AssetEntry, InspectorField};
use acacia_asset::{
    ImportManifest, ImporterCatalog,
    registry::{AssetRegistry, RegistryEntry},
};
use std::path::Path;

pub(super) fn from_registry_entry(
    project_dir: &Path,
    registry: &AssetRegistry,
    catalog: &ImporterCatalog,
    entry: &RegistryEntry,
    import_manifest: &ImportManifest,
    data_manifest: &DataAssetManifest,
    scan: AssetLifecycleScanContext<'_>,
) -> Result<AssetEntry, EditorProjectError> {
    let path = entry.path().to_owned();
    let kind = entry.type_name().to_owned();
    let key = entry.key().to_string();
    let import_record = import_manifest.record_for_output(entry.id());
    let import_binding = super::super::import_settings::resolve_validated_binding(catalog, entry);
    let lifecycle_state = asset_lifecycle_state(project_dir, registry, entry, import_record, scan)?;
    let import_action_sha256 = import_record
        .map(|record| record.action.sha256().to_string())
        .unwrap_or_default();
    // A data asset's concrete type (its `.acaciadata` `type` header) is the
    // ScriptableObject-style identity; surface it in the read-only Kind row so the
    // meta names that type ahead of the bare registry kind.
    // Material `.acaciadata` files return `None` here (their type is the shader,
    // shown by the material section), so this never relabels a material.
    let data_type_name = data_type_name_for_entry(project_dir, &path);
    let kind_label = data_kind_label(&kind, data_type_name.as_deref());
    let mut inspector_fields = vec![
        InspectorField::new("Asset", "Id", entry.id().to_string()),
        InspectorField::new("Asset", "Kind", kind_label),
        InspectorField::new("Asset", "Path", path.clone()),
        InspectorField::new("Asset", "Key", key),
        InspectorField::new("Asset", "Labels", entry.labels().join(", ")),
        InspectorField::new("Import", "State", lifecycle_state.label()),
    ];
    inspector_fields.extend(super::super::import_settings::inspector_fields(
        import_binding.as_ref(),
    )?);
    inspector_fields.extend(super::super::import_inspection::inspector_fields(
        import_manifest.target(),
        import_binding.as_ref(),
        entry.id(),
        import_record,
    ));
    inspector_fields.extend(material_inspector_fields(project_dir, entry.path()));
    #[cfg(feature = "editor-package-acacia-animation3d")]
    inspector_fields.extend(animation_clip_inspector_fields(project_dir, entry.path()));
    inspector_fields.extend(data_inspector_fields(
        project_dir,
        entry.path(),
        data_manifest,
    ));
    inspector_fields.extend(video_inspector_fields(project_dir, entry.path(), &kind));
    #[cfg(feature = "editor-package-acacia-timeline")]
    inspector_fields.extend(timeline_inspector_fields(project_dir, entry.path()));
    #[cfg(feature = "editor-package-acacia-tweening")]
    inspector_fields.extend(super::super::tween::inspector_fields(
        project_dir,
        entry.path(),
    ));

    let mut asset_entry = AssetEntry::new(
        entry.id().to_string(),
        asset_name(&path),
        kind,
        path.clone(),
    )
    .with_labels(entry.labels().to_vec())
    .with_lifecycle_state(lifecycle_state.clone())
    .with_import_action_sha256(import_action_sha256)
    .with_inspector_fields(inspector_fields);
    if let Some(type_name) = data_type_name {
        asset_entry = asset_entry.with_data_type_name(type_name);
    }
    Ok(asset_entry)
}
