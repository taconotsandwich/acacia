//! Harvested schema for editable `.acaciadata` data assets.
//!
//! Unlike materials — whose editable fields are a hand-mirrored static table in
//! [`crate::material_fields`] — data-asset schemas are discovered from the game's
//! own C# `AcaciaData` subclasses. The `DataAssetGenerator` bakes a
//! `Acacia.Generated.DataAssetManifest.Json` constant into the compiled game DLL;
//! `Acacia.Weaver --metadata` reads it and writes `data_manifest.json` beside
//! `behavior_manifest.json` in the editor's scripts-native output. This module
//! parses that file into a lookup keyed by the data type's name so the inspector
//! can render a typed, editable row per harvested field.
//!
//! The manifest lists every field whose type the runtime populate delegate can
//! load. `AssetRef<T>` fields ARE harvested: they decode here as the
//! `{"kind":"assetRef","asset_type":{...}}` variant of
//! [`acacia_api_desc::FieldType`], with the `asset_type` carrying the type
//! argument's catalog key (e.g. `Texture`, `Node`, `AcaciaData`) so the
//! inspector's reference picker can filter by asset kind. A bare
//! `AssetRef` (no declared `asset_type`) keeps the picker unfiltered. On the
//! runtime side a missing or empty UUID `TryParse`s to the empty ref, so an
//! unset reference loads cleanly rather than erroring.

use std::path::Path;

use acacia_api_desc::{DescriptorKey, DescriptorRef, FieldType};
use serde::Deserialize;

/// File name of the harvested data-asset manifest, written by shipped metadata extraction
/// into the same `scripts-native` output directory as `behavior_manifest.json`.
pub const DATA_MANIFEST_FILE: &str = "data_manifest.json";
const DATA_MANIFEST_SCHEMA_V1: u32 = 1;

/// One harvestable field on a data-asset type: the TOML key it reads/writes
/// (the verbatim C# field name — the runtime looks fields up by that name with
/// no casing transform) and the value type that drives the inspector widget and
/// value parsing/validation.
#[derive(Clone, Debug, PartialEq)]
pub struct DataFieldDescriptor {
    /// The TOML key in the `.acaciadata` document, equal to the C# field name.
    /// Doubles as the inspector row's `field_key` so the write path recovers it.
    pub key: String,
    /// The field's value type (widget kind + parsing). Decoded from the
    /// manifest's `acacia_api_desc::FieldType` `{"kind":...}` tag.
    pub ty: FieldType,
}

/// The harvested schema for one concrete `AcaciaData` subclass.
#[derive(Clone, Debug, PartialEq)]
pub struct DataTypeSchema {
    /// Fully qualified C# type name (e.g. `Game.Scripts.WeaponStatsData`).
    pub full_name: String,
    /// Short type name (e.g. `WeaponStatsData`), used as the inspector section
    /// title and as a secondary match key for the file's `type` header.
    pub name: String,
    /// The `XxHash64` type id the data registration uses; carried for parity
    /// with the behavior manifest and possible future wiring (unused by the
    /// inspector slice).
    pub type_id: u64,
    /// Ordered editable fields.
    pub fields: Vec<DataFieldDescriptor>,
}

/// Parsed `data_manifest.json`: every concrete data type discovered by the last
/// script build. Empty when the project has never built scripts (or the build
/// produced no data assets); the inspector degrades to a hint row in that case.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataAssetManifest {
    types: Vec<DataTypeSchema>,
}

impl DataAssetManifest {
    /// Find the schema whose `type` header matches `type_header`. A data
    /// `.acaciadata` file's header is the short type name (mirroring how
    /// `Assets.RegisterDataAssetType` keys off the simple name), but match the
    /// fully qualified name too so a project that authored the long form still
    /// resolves.
    pub fn lookup(&self, type_header: &str) -> Option<&DataTypeSchema> {
        self.types
            .iter()
            .find(|schema| schema.name == type_header || schema.full_name == type_header)
    }

    /// Whether any data type was harvested. An empty manifest means the inspector
    /// shows the graceful-degradation hint instead of editable rows.
    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    /// The short names of every harvested data type, in manifest order. Drives the
    /// "New Data Asset" type picker; a header authored from a short name resolves
    /// back through [`Self::lookup`].
    pub fn type_names(&self) -> Vec<String> {
        self.types
            .iter()
            .map(|schema| schema.name.clone())
            .collect()
    }

    /// Parse a manifest from its JSON text. An unknown schema version or malformed
    /// JSON yields an error; the caller decides whether that is fatal (it is not
    /// for the inspector, which falls back to the hint row).
    pub fn from_json(text: &str) -> Result<Self, DataManifestError> {
        let file: DataManifestFile =
            serde_json::from_str(text).map_err(|err| DataManifestError::Parse(err.to_string()))?;
        if file.schema_version != DATA_MANIFEST_SCHEMA_V1 {
            return Err(DataManifestError::UnsupportedVersion(file.schema_version));
        }
        let types = file
            .types
            .into_iter()
            .map(|raw| DataTypeSchema {
                full_name: raw.full_name,
                name: raw.name,
                type_id: raw.type_id,
                fields: raw
                    .fields
                    .into_iter()
                    .map(|field| DataFieldDescriptor {
                        key: field.toml_key,
                        ty: field.ty,
                    })
                    .collect(),
            })
            .collect();
        Ok(Self { types })
    }

    /// Load the manifest from `<scripts_native_dir>/data_manifest.json`. A missing
    /// file is not an error — it is the normal state of a never-built project — so
    /// it returns an empty manifest; only a present-but-invalid file errors.
    pub fn load(scripts_native_dir: &Path) -> Result<Self, DataManifestError> {
        let path = scripts_native_dir.join(DATA_MANIFEST_FILE);
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(&path).map_err(|err| DataManifestError::Io {
            path: path.display().to_string(),
            message: err.to_string(),
        })?;
        Self::from_json(&text)
    }
}

/// Built-in first-party data schemas that are not harvested from project scripts.
///
/// These are intentionally not merged into [`DataAssetManifest::type_names`], so
/// engine internals do not appear in the project's "New Data Asset" menu.
pub fn builtin_engine_data_schema(type_header: &str) -> Option<DataTypeSchema> {
    let short = match type_header.strip_prefix("Acacia.Engine.") {
        Some(qualified) => qualified.rsplit('.').next()?,
        None if !type_header.contains('.') => type_header,
        None => return None,
    };
    match short {
        "AcaciaRendererAsset3D" => Some(renderer_schema(
            type_header,
            "AcaciaRendererAsset3D",
            vec![field("rendering_path", FieldType::I32)],
        )),
        "AcaciaRendererAsset2D" => Some(renderer_schema(
            type_header,
            "AcaciaRendererAsset2D",
            Vec::new(),
        )),
        "AcaciaShadowFeature" => Some(feature_schema(
            type_header,
            "AcaciaShadowFeature",
            vec![
                field("atlas_size", FieldType::I32),
                field("cascade_count", FieldType::I32),
                field("max_distance", FieldType::F32),
                field("depth_bias", FieldType::F32),
                field("slope_bias", FieldType::F32),
                field("normal_bias", FieldType::F32),
                field("filter_radius", FieldType::I32),
                field("cascade_split_lambda", FieldType::F32),
                field("quality", FieldType::I32),
            ],
        )),
        "AcaciaForwardPlusLightingFeature" => Some(feature_schema(
            type_header,
            "AcaciaForwardPlusLightingFeature",
            vec![
                field("tile_size", FieldType::I32),
                field("cluster_count_z", FieldType::I32),
                field("max_lights_per_cluster", FieldType::I32),
            ],
        )),
        "AcaciaSsaoFeature" => Some(feature_schema(
            type_header,
            "AcaciaSsaoFeature",
            vec![
                field("radius", FieldType::F32),
                field("bias", FieldType::F32),
                field("sample_count", FieldType::I32),
            ],
        )),
        "AcaciaBloomFeature" => Some(feature_schema(
            type_header,
            "AcaciaBloomFeature",
            vec![
                field("threshold", FieldType::F32),
                field("intensity", FieldType::F32),
                field("scatter", FieldType::F32),
                field("max_iterations", FieldType::I32),
            ],
        )),
        "AcaciaColorGradingFeature" => Some(feature_schema(
            type_header,
            "AcaciaColorGradingFeature",
            vec![
                field("mode", FieldType::I32),
                field("post_exposure", FieldType::F32),
                field("contrast", FieldType::F32),
                field("saturation", FieldType::F32),
                field("temperature", FieldType::F32),
                field("tint", FieldType::F32),
                field("lut", FieldType::String),
            ],
        )),
        "AcaciaAntiAliasingFeature" => Some(feature_schema(
            type_header,
            "AcaciaAntiAliasingFeature",
            vec![
                field("mode", FieldType::I32),
                field("quality", FieldType::I32),
                field("sharpness", FieldType::F32),
            ],
        )),
        "AcaciaSkyboxFeature" => Some(feature_schema(
            type_header,
            "AcaciaSkyboxFeature",
            vec![
                field("face_px", FieldType::String),
                field("face_nx", FieldType::String),
                field("face_py", FieldType::String),
                field("face_ny", FieldType::String),
                field("face_pz", FieldType::String),
                field("face_nz", FieldType::String),
                field("intensity", FieldType::F32),
            ],
        )),
        "AcaciaTonemapFeature" => Some(feature_schema(
            type_header,
            "AcaciaTonemapFeature",
            vec![
                field("exposure", FieldType::F32),
                field("contrast", FieldType::F32),
            ],
        )),
        "AcaciaIndirectDrawFeature" => Some(feature_schema(
            type_header,
            "AcaciaIndirectDrawFeature",
            vec![
                field("max_draws", FieldType::I32),
                field("compact_draws", FieldType::Bool),
            ],
        )),
        "AcaciaOpaqueFeature"
        | "AcaciaTransparentFeature"
        | "AcaciaGBufferFeature"
        | "AcaciaDepthCopyFeature"
        | "AcaciaDeferredLightingFeature"
        | "AcaciaDecalFeature"
        | "AcaciaRenderFeature2D"
        | "AcaciaUiOverlayFeature"
        | "AcaciaUiScreenCameraFeature"
        | "AcaciaUiWorldSpaceFeature"
        | "AcaciaCompositeFeature"
        | "AcaciaRendererFeatureAsset"
        | "AcaciaRendererFeatureAsset3D"
        | "AcaciaRendererFeatureAsset2D" => Some(feature_schema(type_header, short, Vec::new())),
        _ => None,
    }
}

fn schema(full_name: &str, name: &str, fields: Vec<DataFieldDescriptor>) -> DataTypeSchema {
    DataTypeSchema {
        full_name: full_name.to_string(),
        name: name.to_string(),
        type_id: 0,
        fields,
    }
}

fn feature_schema(
    full_name: &str,
    name: &str,
    mut fields: Vec<DataFieldDescriptor>,
) -> DataTypeSchema {
    let mut base = vec![
        field("enabled", FieldType::Bool),
        field("order", FieldType::I32),
    ];
    base.append(&mut fields);
    schema(full_name, name, base)
}

fn renderer_schema(
    full_name: &str,
    name: &str,
    mut fields: Vec<DataFieldDescriptor>,
) -> DataTypeSchema {
    fields.extend([
        field("render_scale", FieldType::F32),
        field("hdr_format", FieldType::I32),
        field("ldr_format", FieldType::I32),
        field("depth_format", FieldType::I32),
        field("sample_count", FieldType::I32),
        field(
            "feature_assets",
            FieldType::Array {
                element: Box::new(asset_ref("AcaciaRendererFeatureAsset")),
            },
        ),
    ]);
    schema(full_name, name, fields)
}

fn field(key: &str, ty: FieldType) -> DataFieldDescriptor {
    DataFieldDescriptor {
        key: key.to_string(),
        ty,
    }
}

fn asset_ref(asset_type: &str) -> FieldType {
    FieldType::AssetRef {
        asset_type: Some(DescriptorRef::new(
            DescriptorKey::new(asset_type).expect("built-in asset descriptor key must be valid"),
        )),
    }
}

/// Why a `data_manifest.json` could not be turned into a schema. The inspector
/// treats every variant as "no editable schema available" and falls back to the
/// graceful-degradation hint, but the variants are distinct so a caller that
/// wants to surface the cause (e.g. a console warning) can.
#[derive(Debug, thiserror::Error)]
pub enum DataManifestError {
    #[error("failed to read data manifest {path}: {message}")]
    Io { path: String, message: String },

    #[error("data manifest is invalid: {0}")]
    Parse(String),

    #[error("unsupported data manifest schema version {0}; expected v1")]
    UnsupportedVersion(u32),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DataManifestFile {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    #[serde(default)]
    types: Vec<DataTypeRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DataTypeRaw {
    #[serde(rename = "fullName")]
    full_name: String,
    name: String,
    #[serde(rename = "typeId")]
    type_id: u64,
    #[serde(default)]
    fields: Vec<DataFieldRaw>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DataFieldRaw {
    #[serde(rename = "name")]
    _name: String,
    #[serde(rename = "tomlKey")]
    toml_key: String,
    #[serde(rename = "type")]
    ty: FieldType,
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEAPON_MANIFEST: &str = r#"{
        "schemaVersion": 1,
        "types": [
            {
                "fullName": "Game.Scripts.WeaponStatsData",
                "name": "WeaponStatsData",
                "typeId": 12237972924346918120,
                "fields": [
                    { "name": "kind", "tomlKey": "kind", "type": { "kind": "string" } },
                    { "name": "level", "tomlKey": "level", "type": { "kind": "i32" } },
                    { "name": "power", "tomlKey": "power", "type": { "kind": "i32" } }
                ]
            },
            {
                "fullName": "Game.Scripts.DialogData",
                "name": "DialogData",
                "typeId": 14433825520200229556,
                "fields": [
                    { "name": "kind", "tomlKey": "kind", "type": { "kind": "string" } },
                    {
                        "name": "lines",
                        "tomlKey": "lines",
                        "type": { "kind": "array", "element": { "kind": "string" } }
                    }
                ]
            }
        ]
    }"#;

    #[test]
    fn builtin_engine_schema_resolves_deep_header_with_bare_fields() {
        let deep_header = "Acacia.Engine.Rendering3D.AcaciaShadowFeature";
        let bare = builtin_engine_data_schema("AcaciaShadowFeature").unwrap();
        let deep = builtin_engine_data_schema(deep_header).unwrap();

        assert_eq!(deep.fields, bare.fields);
        assert_eq!(deep.full_name, deep_header);
    }

    #[test]
    fn builtin_engine_schema_resolves_bare_header_with_original_full_name() {
        let bare_header = "AcaciaShadowFeature";
        let schema = builtin_engine_data_schema(bare_header).unwrap();

        assert_eq!(schema.full_name, bare_header);
    }

    #[test]
    fn builtin_engine_schema_rejects_non_engine_qualified_header_collision() {
        assert!(builtin_engine_data_schema("Game.Scripts.AcaciaShadowFeature").is_none());
    }

    #[test]
    fn parses_scalar_schema_and_looks_up_by_short_and_full_name() {
        let manifest = DataAssetManifest::from_json(WEAPON_MANIFEST).unwrap();
        assert!(!manifest.is_empty());

        let weapon = manifest.lookup("WeaponStatsData").unwrap();
        assert_eq!(weapon.full_name, "Game.Scripts.WeaponStatsData");
        assert_eq!(weapon.type_id, 12237972924346918120);
        let keys: Vec<&str> = weapon.fields.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, vec!["kind", "level", "power"]);
        assert_eq!(weapon.fields[0].ty, FieldType::String);
        assert_eq!(weapon.fields[1].ty, FieldType::I32);

        // Looking up by the fully qualified name resolves the same schema.
        assert_eq!(
            manifest
                .lookup("Game.Scripts.WeaponStatsData")
                .unwrap()
                .name,
            "WeaponStatsData"
        );
    }

    #[test]
    fn parses_array_field_type() {
        let manifest = DataAssetManifest::from_json(WEAPON_MANIFEST).unwrap();
        let dialog = manifest.lookup("DialogData").unwrap();
        let lines = dialog.fields.iter().find(|f| f.key == "lines").unwrap();
        assert_eq!(
            lines.ty,
            FieldType::Array {
                element: Box::new(FieldType::String)
            }
        );
    }

    #[test]
    fn unknown_type_header_is_absent() {
        let manifest = DataAssetManifest::from_json(WEAPON_MANIFEST).unwrap();
        assert!(manifest.lookup("ArmorStatsData").is_none());
    }

    #[test]
    fn type_names_lists_short_names_in_manifest_order() {
        let manifest = DataAssetManifest::from_json(WEAPON_MANIFEST).unwrap();
        assert_eq!(
            manifest.type_names(),
            vec!["WeaponStatsData".to_string(), "DialogData".to_string()]
        );
        assert!(DataAssetManifest::default().type_names().is_empty());
    }

    #[test]
    fn empty_manifest_default_is_empty() {
        assert!(DataAssetManifest::default().is_empty());
        assert!(DataAssetManifest::default().lookup("Anything").is_none());
    }

    #[test]
    fn unsupported_version_is_rejected() {
        let err =
            DataAssetManifest::from_json(r#"{"schemaVersion": 99, "types": []}"#).unwrap_err();
        assert!(matches!(err, DataManifestError::UnsupportedVersion(99)));
    }

    #[test]
    fn malformed_json_is_rejected() {
        let err = DataAssetManifest::from_json("not json").unwrap_err();
        assert!(matches!(err, DataManifestError::Parse(_)));
    }

    #[test]
    fn fixed_v1_manifest_records_reject_unknown_fields() {
        for json in [
            r#"{"schemaVersion":1,"types":[],"unexpected":true}"#,
            r#"{"schemaVersion":1,"types":[{"fullName":"G.Data","name":"Data","typeId":1,"fields":[],"unexpected":true}]}"#,
            r#"{"schemaVersion":1,"types":[{"fullName":"G.Data","name":"Data","typeId":1,"fields":[{"name":"value","tomlKey":"value","type":{"kind":"i32"},"unexpected":true}]}]}"#,
        ] {
            assert!(matches!(
                DataAssetManifest::from_json(json),
                Err(DataManifestError::Parse(_))
            ));
        }
    }

    #[test]
    fn parses_typed_and_bare_asset_ref_fields() {
        // An `AssetRef<T>` field is `{"kind":"assetRef", "asset_type": ...}`
        // (the serde key the Rust `FieldType` derive expects). A typed ref carries
        // `asset_type: {id, key}` where `key` is the target asset's catalog key;
        // a bare `AssetRef` carries `asset_type: null`.
        let json = r#"{
            "schemaVersion": 1,
            "types": [{
                "fullName": "G.EnemyData",
                "name": "EnemyData",
                "typeId": 1,
                "fields": [
                    {
                        "name": "icon",
                        "tomlKey": "icon",
                        "type": {
                            "kind": "assetRef",
                            "asset_type": {
                                "id": "ca8a3842-6b76-5869-93c2-15a943395265",
                                "key": "Texture"
                            }
                        }
                    },
                    {
                        "name": "anything",
                        "tomlKey": "anything",
                        "type": { "kind": "assetRef", "asset_type": null }
                    }
                ]
            }]
        }"#;
        let manifest = DataAssetManifest::from_json(json).unwrap();
        let fields = &manifest.lookup("EnemyData").unwrap().fields;

        // The typed ref keeps the catalog key for the picker's kind filter.
        match &fields[0].ty {
            FieldType::AssetRef {
                asset_type: Some(descriptor),
            } => assert_eq!(descriptor.key.as_str(), "Texture"),
            other => panic!("expected typed assetRef, got {other:?}"),
        }
        // The bare ref has no declared type, so the picker is unfiltered.
        assert_eq!(fields[1].ty, FieldType::AssetRef { asset_type: None });
    }

    #[test]
    fn enum_field_carries_variants() {
        let json = r#"{
            "schemaVersion": 1,
            "types": [{
                "fullName": "G.LootData",
                "name": "LootData",
                "typeId": 1,
                "fields": [{
                    "name": "rarity",
                    "tomlKey": "rarity",
                    "type": { "kind": "enum", "variants": ["Common", "Rare", "Epic"] }
                }]
            }]
        }"#;
        let manifest = DataAssetManifest::from_json(json).unwrap();
        let rarity = &manifest.lookup("LootData").unwrap().fields[0];
        assert_eq!(
            rarity.ty,
            FieldType::Enum {
                variants: vec!["Common".to_string(), "Rare".to_string(), "Epic".to_string()]
            }
        );
    }
}
