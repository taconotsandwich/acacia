use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeAnalyzeRequest {
    pub source: String,
    pub asset_dir: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeAnalyzeResult {
    pub fingerprint_inputs: Vec<String>,
    pub claimed_sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeFingerprintRequest {
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
pub struct NativeImportProfile {
    pub name: String,
    pub texture_format: NativeTextureFormat,
    pub max_texture_size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeImportRequest {
    pub asset_id: String,
    pub source_path: String,
    pub cache_dir: String,
    pub dependencies: Vec<String>,
    pub asset_dir: Option<String>,
    pub source_relative_path: Option<String>,
    pub asset_ids_by_path: BTreeMap<String, String>,
    pub fingerprint_inputs: Vec<String>,
    pub active_profile: NativeImportProfile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeImportOutput {
    pub subasset: Option<String>,
    pub type_name: String,
    pub output_path: String,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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
}
