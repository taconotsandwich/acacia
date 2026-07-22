use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_dylib::{
    decode_native_importer_message, encode_native_importer_message, export_lib,
    release_owned_native_importer_response, NativeAnalyzeRequest, NativeAnalyzeResult, NativeBytes,
    NativeFingerprintRequest, NativeFingerprintResult, NativeImportOutput, NativeImportRequest,
    NativeImportResult, NativeImporterDeclaration, NativeImporterManifest, NativeImporterResponse,
    ABI_V1, NATIVE_IMPORTER_STAGE_SOURCE,
};

static ANALYZED: AtomicBool = AtomicBool::new(false);
static FINGERPRINTED: AtomicBool = AtomicBool::new(false);

static EXTENSIONS: [NativeBytes; 1] = [NativeBytes::from_static(b"nwf")];

static IMPORTERS: [NativeImporterDeclaration; 1] = [NativeImporterDeclaration {
    id: NativeBytes::from_static(b"test.native-workflow"),
    algorithm_version: NativeBytes::from_static(b"1"),
    package: NativeBytes::from_static(b"native-workflow"),
    extensions: EXTENSIONS.as_ptr(),
    extension_count: EXTENSIONS.len(),
    stage: NATIVE_IMPORTER_STAGE_SOURCE,
    analyze: Some(analyze),
    fingerprint_salt: Some(fingerprint_salt),
    import: Some(import),
}];

macro_rules! encode_response {
    ($value:expr) => {
        match encode_native_importer_message(&$value) {
            Ok(payload) => NativeImporterResponse::success(payload),
            Err(error) => NativeImporterResponse::failure(error.to_string()),
        }
    };
}

unsafe extern "C-unwind" fn analyze(request: NativeBytes) -> NativeImporterResponse {
    let bytes = match request_bytes(&request) {
        Ok(bytes) => bytes,
        Err(response) => return response,
    };
    let request: NativeAnalyzeRequest = match decode_native_importer_message(bytes) {
        Ok(request) => request,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    ANALYZED.store(true, Ordering::Release);
    encode_response!(NativeAnalyzeResult {
        fingerprint_inputs: vec![format!("{}.fingerprint", request.source)],
        claimed_sources: Vec::new(),
    })
}

unsafe extern "C-unwind" fn fingerprint_salt(request: NativeBytes) -> NativeImporterResponse {
    let bytes = match request_bytes(&request) {
        Ok(bytes) => bytes,
        Err(response) => return response,
    };
    let request: NativeFingerprintRequest = match decode_native_importer_message(bytes) {
        Ok(request) => request,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    FINGERPRINTED.store(true, Ordering::Release);
    encode_response!(NativeFingerprintResult {
        salt: format!("native-workflow:{}", request.source),
    })
}

unsafe extern "C-unwind" fn import(request: NativeBytes) -> NativeImporterResponse {
    let bytes = match request_bytes(&request) {
        Ok(bytes) => bytes,
        Err(response) => return response,
    };
    let request: NativeImportRequest = match decode_native_importer_message(bytes) {
        Ok(request) => request,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    if !ANALYZED.load(Ordering::Acquire) || !FINGERPRINTED.load(Ordering::Acquire) {
        return NativeImporterResponse::failure(
            "import callback ran before analyze and fingerprint_salt",
        );
    }

    let expected_fingerprint_inputs = vec![format!("{}.fingerprint", request.source_path)];
    if request.fingerprint_inputs != expected_fingerprint_inputs {
        return NativeImporterResponse::failure("fingerprint inputs did not reach import intact");
    }

    let source = match std::fs::read(&request.source_path) {
        Ok(source) => source,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    let fingerprint_input = match std::fs::read(&expected_fingerprint_inputs[0]) {
        Ok(input) => input,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    let output_path = Path::new(&request.cache_dir)
        .join(&request.active_profile.name)
        .join("native-workflow.bin");
    let Some(output_parent) = output_path.parent() else {
        return NativeImporterResponse::failure("output path has no parent");
    };
    if let Err(error) = std::fs::create_dir_all(output_parent) {
        return NativeImporterResponse::failure(error.to_string());
    }
    let mut output = source;
    output.push(b'|');
    output.extend_from_slice(&fingerprint_input);
    if let Err(error) = std::fs::write(&output_path, output) {
        return NativeImporterResponse::failure(error.to_string());
    }

    encode_response!(NativeImportResult {
        outputs: vec![NativeImportOutput {
            subasset: None,
            type_name: "NativeWorkflowAsset".to_owned(),
            output_path: output_path.to_string_lossy().into_owned(),
            dependencies: Vec::new(),
        }],
        fingerprint_inputs: request.fingerprint_inputs,
    })
}

fn request_bytes(request: &NativeBytes) -> Result<&[u8], NativeImporterResponse> {
    let bytes = if request.len == 0 {
        &[]
    } else if request.data.is_null() {
        return Err(NativeImporterResponse::failure("request pointer is null"));
    } else {
        unsafe { std::slice::from_raw_parts(request.data, request.len) }
    };
    Ok(bytes)
}

#[no_mangle]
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
