use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_asset::{
    invoke_importer, AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest,
    ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
    ImporterSettingsSchema,
};
use acacia_dylib::{
    export_lib, release_owned_native_importer_response, NativeBytes, NativeImporterDeclaration,
    NativeImporterManifest, NativeImporterResponse, ABI_V1,
};
use acacia_import_protocol::{decode_importer_request, encode_importer_response};

static ANALYZED: AtomicBool = AtomicBool::new(false);

const WORKFLOW_DECLARATION: &[u8] = br#"{
    "metadata":{
        "id":"test.native-workflow",
        "algorithm_version":"1",
        "package":"native-importer-workflow",
        "extensions":["nwf"],
        "stage":"source"
    },
    "settings_schema":{}
}"#;

static IMPORTERS: [NativeImporterDeclaration; 1] = [NativeImporterDeclaration {
    declaration: NativeBytes::from_static(WORKFLOW_DECLARATION),
    invoke: Some(invoke),
}];

struct WorkflowImporter;

impl Importer for WorkflowImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test.native-workflow",
            "1",
            "native-importer-workflow",
            ["nwf"],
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
        ANALYZED.store(true, Ordering::Release);
        Ok(ImportAnalysis::new(format!(
            "native-workflow:{}:{}",
            std::process::id(),
            request.source_path()
        ))?
        .with_source_inputs(vec![PathBuf::from(format!(
            "{}.meta",
            request.source_path()
        ))])?)
    }

    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        if !ANALYZED.load(Ordering::Acquire) {
            return Err(AssetRegistryError::Import(
                "execute action ran before analyze".to_owned(),
            ));
        }

        let source = std::fs::read(request.source_path())?;
        if source == b"abort-worker" {
            std::process::abort();
        }
        let output_path = request.output_path(request.asset_id());
        std::fs::write(&output_path, source)?;

        Ok(ImportResult::single(
            request.asset_id(),
            "NativeWorkflowAsset",
            output_path,
            Vec::new(),
        ))
    }
}

unsafe extern "C-unwind" fn invoke(request: NativeBytes) -> NativeImporterResponse {
    let request_bytes = match copy_request_bytes(request) {
        Ok(bytes) => bytes,
        Err(error) => return NativeImporterResponse::failure(error),
    };
    let request = match decode_importer_request(&request_bytes) {
        Ok(request) => request,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    let response = match invoke_importer(&WorkflowImporter, request) {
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
    Ok(unsafe { std::slice::from_raw_parts(request.data, request.len) }.to_vec())
}

#[unsafe(no_mangle)]
pub extern "C-unwind" fn _acacia_importers() -> NativeImporterManifest {
    NativeImporterManifest {
        abi_version: ABI_V1,
        importers: IMPORTERS.as_ptr(),
        importer_count: IMPORTERS.len(),
        release_response: Some(release_owned_native_importer_response),
    }
}

export_lib! {
    name: "native_importer_workflow",
    version: "0.1.0",
    exports: [_acacia_importers],
}
