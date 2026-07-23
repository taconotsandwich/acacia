use std::collections::BTreeMap;

use acacia_asset::ImporterSettings;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

fn deserialize_required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeAnalyzeRequest {
    pub source: String,
    pub asset_dir: String,
    pub settings: ImporterSettings,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeAnalyzeResult {
    pub fingerprint_inputs: Vec<String>,
    pub claimed_sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeFingerprintRequest {
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeFingerprintResult {
    pub salt: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeTextureFormat {
    Original,
    Bc,
    Astc,
    Etc2,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeImportProfile {
    pub name: String,
    pub texture_format: NativeTextureFormat,
    pub max_texture_size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeImportRequest {
    pub asset_id: String,
    pub source_path: String,
    pub cache_dir: String,
    pub dependencies: Vec<String>,
    #[serde(deserialize_with = "deserialize_required_option")]
    pub asset_dir: Option<String>,
    #[serde(deserialize_with = "deserialize_required_option")]
    pub source_relative_path: Option<String>,
    pub asset_ids_by_path: BTreeMap<String, String>,
    pub fingerprint_inputs: Vec<String>,
    pub settings: ImporterSettings,
    pub active_profile: NativeImportProfile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeImportOutput {
    #[serde(deserialize_with = "deserialize_required_option")]
    pub subasset: Option<String>,
    pub type_name: String,
    pub output_path: String,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeImportResult {
    pub outputs: Vec<NativeImportOutput>,
    pub fingerprint_inputs: Vec<String>,
}

pub fn encode_native_importer_message<T: Serialize>(
    message: &T,
) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(message)
}

pub fn decode_native_importer_message<T: DeserializeOwned>(
    message: &[u8],
) -> Result<T, serde_json::Error> {
    serde_json::from_slice(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::ImporterSettingValue;

    fn assert_unknown_field_rejected<T>(message: &T)
    where
        T: Serialize + DeserializeOwned,
    {
        let mut encoded = serde_json::to_value(message).expect("encode wire message");
        encoded
            .as_object_mut()
            .expect("wire message encodes as an object")
            .insert("unexpected".to_owned(), serde_json::Value::Bool(true));
        let encoded = serde_json::to_vec(&encoded).expect("encode modified wire message");
        let error = decode_native_importer_message::<T>(&encoded)
            .err()
            .expect("unknown wire field must be rejected");
        assert!(
            error.to_string().contains("unknown field `unexpected`"),
            "unexpected decode error: {error}"
        );
    }

    fn assert_missing_field_rejected<T>(message: &T, field: &str)
    where
        T: Serialize + DeserializeOwned,
    {
        let mut encoded = serde_json::to_value(message).expect("encode wire message");
        encoded
            .as_object_mut()
            .expect("wire message encodes as an object")
            .remove(field)
            .expect("field exists before removal");
        let encoded = serde_json::to_vec(&encoded).expect("encode modified wire message");
        let error = decode_native_importer_message::<T>(&encoded)
            .err()
            .expect("missing wire field must be rejected");
        assert!(
            error
                .to_string()
                .contains(&format!("missing field `{field}`")),
            "unexpected decode error: {error}"
        );
    }

    #[test]
    fn import_request_round_trips_all_mutable_context_fields() {
        let request = NativeImportRequest {
            asset_id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_owned(),
            source_path: "/project/assets/model.gltf".to_owned(),
            cache_dir: "/project/.acacia-cache/imports".to_owned(),
            dependencies: vec!["11111111-2222-3333-4444-555555555555".to_owned()],
            asset_dir: Some("/project/assets".to_owned()),
            source_relative_path: Some("model.gltf".to_owned()),
            asset_ids_by_path: BTreeMap::from([(
                "asset://texture.png".to_owned(),
                "99999999-8888-7777-6666-555555555555".to_owned(),
            )]),
            fingerprint_inputs: vec!["/project/assets/model.bin".to_owned()],
            settings: ImporterSettings::new([
                ("mode", ImporterSettingValue::String("quality".to_owned())),
                ("quality", ImporterSettingValue::Integer(75)),
            ])
            .expect("valid importer settings"),
            active_profile: NativeImportProfile {
                name: "mobile".to_owned(),
                texture_format: NativeTextureFormat::Astc,
                max_texture_size: 2_048,
            },
        };

        let encoded = encode_native_importer_message(&request).expect("encode request");
        let decoded: NativeImportRequest =
            decode_native_importer_message(&encoded).expect("decode request");
        assert_eq!(decoded, request);
    }

    #[test]
    fn analysis_and_import_results_round_trip() {
        let analysis = NativeAnalyzeResult {
            fingerprint_inputs: vec!["mesh.bin".to_owned()],
            claimed_sources: vec!["texture.png".to_owned()],
        };
        let encoded = encode_native_importer_message(&analysis).expect("encode analysis");
        let decoded: NativeAnalyzeResult =
            decode_native_importer_message(&encoded).expect("decode analysis");
        assert_eq!(decoded, analysis);

        let result = NativeImportResult {
            outputs: vec![NativeImportOutput {
                subasset: None,
                type_name: "Mesh".to_owned(),
                output_path: "/cache/mesh.bin".to_owned(),
                dependencies: Vec::new(),
            }],
            fingerprint_inputs: vec!["mesh.bin".to_owned()],
        };
        let encoded = encode_native_importer_message(&result).expect("encode import result");
        let decoded: NativeImportResult =
            decode_native_importer_message(&encoded).expect("decode import result");
        assert_eq!(decoded, result);
    }

    #[test]
    fn every_wire_object_rejects_unknown_fields() {
        let profile = NativeImportProfile {
            name: "desktop".to_owned(),
            texture_format: NativeTextureFormat::Bc,
            max_texture_size: 4_096,
        };
        let output = NativeImportOutput {
            subasset: Some("mesh".to_owned()),
            type_name: "Mesh".to_owned(),
            output_path: "/cache/mesh.bin".to_owned(),
            dependencies: Vec::new(),
        };

        assert_unknown_field_rejected(&NativeAnalyzeRequest {
            source: "/project/assets/model.gltf".to_owned(),
            asset_dir: "/project/assets".to_owned(),
            settings: ImporterSettings::empty(),
        });
        assert_unknown_field_rejected(&NativeAnalyzeResult::default());
        assert_unknown_field_rejected(&NativeFingerprintRequest {
            source: "/project/assets/model.gltf".to_owned(),
        });
        assert_unknown_field_rejected(&NativeFingerprintResult {
            salt: "v1".to_owned(),
        });
        assert_unknown_field_rejected(&profile);
        assert_unknown_field_rejected(&NativeImportRequest {
            asset_id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_owned(),
            source_path: "/project/assets/model.gltf".to_owned(),
            cache_dir: "/project/.acacia-cache/imports".to_owned(),
            dependencies: Vec::new(),
            asset_dir: Some("/project/assets".to_owned()),
            source_relative_path: Some("model.gltf".to_owned()),
            asset_ids_by_path: BTreeMap::new(),
            fingerprint_inputs: Vec::new(),
            settings: ImporterSettings::empty(),
            active_profile: profile,
        });
        assert_unknown_field_rejected(&output);
        assert_unknown_field_rejected(&NativeImportResult {
            outputs: vec![output],
            fingerprint_inputs: Vec::new(),
        });
    }

    #[test]
    fn required_wire_fields_must_be_present() {
        let analyze = NativeAnalyzeRequest {
            source: "/project/assets/model.gltf".to_owned(),
            asset_dir: "/project/assets".to_owned(),
            settings: ImporterSettings::empty(),
        };
        assert_missing_field_rejected(&analyze, "settings");

        let request = NativeImportRequest {
            asset_id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".to_owned(),
            source_path: "/project/assets/model.gltf".to_owned(),
            cache_dir: "/project/.acacia-cache/imports".to_owned(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: BTreeMap::new(),
            fingerprint_inputs: Vec::new(),
            settings: ImporterSettings::empty(),
            active_profile: NativeImportProfile {
                name: "desktop".to_owned(),
                texture_format: NativeTextureFormat::Bc,
                max_texture_size: 4_096,
            },
        };
        assert_missing_field_rejected(&request, "asset_dir");
        assert_missing_field_rejected(&request, "source_relative_path");
        assert_missing_field_rejected(&request, "settings");

        let output = NativeImportOutput {
            subasset: None,
            type_name: "Mesh".to_owned(),
            output_path: "/cache/mesh.bin".to_owned(),
            dependencies: Vec::new(),
        };
        assert_missing_field_rejected(&output, "subasset");
    }
}
