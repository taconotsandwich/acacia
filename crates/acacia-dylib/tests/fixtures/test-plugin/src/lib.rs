use std::path::PathBuf;

use acacia_asset::{
    invoke_importer, AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest,
    ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
    ImporterSettingsSchema,
};
use acacia_dylib::{
    export_plugin, release_owned_native_importer_response, set_last_error, NativeBytes,
    NativeImporterDeclaration, NativeImporterManifest, NativeImporterResponse, NATIVE_IMPORTER_ABI,
};
use acacia_import_protocol::{decode_importer_request, encode_importer_response};

include!("test_plugin_exports.rs");

#[unsafe(no_mangle)]
pub extern "C" fn add(a: i32, b: i32) -> i32 {
    a + b
}

#[unsafe(no_mangle)]
pub extern "C" fn get_value() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn record_error() -> i32 {
    set_last_error("test-plugin failure");
    -1
}

const FIXTURE_DECLARATION: &[u8] = br#"{
    "metadata":{
        "id":"fixture-native",
        "algorithm_version":"1",
        "package":"fixture-package",
        "extensions":["fixture"],
        "stage":"source"
    },
    "settings_schema":{}
}"#;

const IMPORTERS: &[NativeImporterDeclaration] = &[NativeImporterDeclaration {
    declaration: NativeBytes::from_static(FIXTURE_DECLARATION),
    invoke: Some(invoke_fixture),
}];

struct FixtureImporter;

impl Importer for FixtureImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "fixture-native",
            "1",
            "fixture-package",
            ["fixture"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        Ok(
            ImportAnalysis::new(format!("fixture:{}", request.source_path()))?
                .with_source_inputs(vec![PathBuf::from(format!(
                    "{}.dependency",
                    request.source_path()
                ))])?
                .with_resolved_asset_references(request, ["project://assets/dependency.fixture"])?,
        )
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let output_path = request.output_path(request.asset_id());
        let source = std::fs::read(request.source_path())?;
        std::fs::write(&output_path, source)?;
        Ok(ImportResult::single(
            request.asset_id(),
            "FixtureNativeAsset",
            output_path,
            request
                .asset_dependencies()
                .iter()
                .map(|dependency| dependency.asset_id())
                .collect(),
        ))
    }
}

/// # Safety
///
/// A non-empty `request` must name `len` readable bytes for the call, as
/// `NativeBytes` requires of host requests.
unsafe extern "C-unwind" fn invoke_fixture(request: NativeBytes) -> NativeImporterResponse {
    let request_bytes = match copy_request_bytes(request) {
        Ok(bytes) => bytes,
        Err(error) => return NativeImporterResponse::failure(error),
    };
    let request = match decode_importer_request(&request_bytes) {
        Ok(request) => request,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    let response = match invoke_importer(&FixtureImporter, request) {
        Ok(response) => response,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    match encode_importer_response(&response) {
        Ok(payload) => NativeImporterResponse::success(payload),
        Err(error) => NativeImporterResponse::failure(error.to_string()),
    }
}

fn copy_request_bytes(request: NativeBytes) -> Result<Vec<u8>, String> {
    if request.len == 0 {
        return Ok(Vec::new());
    }
    if request.data.is_null() {
        return Err("request pointer is null".to_owned());
    }
    if request.len > isize::MAX as usize {
        return Err("request length exceeds isize::MAX".to_owned());
    }
    // SAFETY: the pointer is non-null and the length is at most isize::MAX
    // (checked above), and the host keeps request bytes valid for the callback.
    Ok(unsafe { std::slice::from_raw_parts(request.data, request.len) }.to_vec())
}

#[unsafe(no_mangle)]
pub extern "C-unwind" fn _acacia_importers() -> NativeImporterManifest {
    NativeImporterManifest {
        abi_version: NATIVE_IMPORTER_ABI,
        importers: IMPORTERS.as_ptr(),
        importer_count: IMPORTERS.len(),
        release_response: Some(release_owned_native_importer_response),
    }
}

export_plugin! {
    name: "test_plugin",
    version: "0.1.0",
    exports: TEST_PLUGIN_EXPORTS,
}
