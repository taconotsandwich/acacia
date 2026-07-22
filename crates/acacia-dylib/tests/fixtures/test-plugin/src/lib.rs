use acacia_dylib::{
    decode_native_importer_message, encode_native_importer_message, export_lib,
    release_owned_native_importer_response, NativeAnalyzeRequest, NativeAnalyzeResult, NativeBytes,
    NativeFingerprintRequest, NativeFingerprintResult, NativeImportOutput, NativeImportRequest,
    NativeImportResult, NativeImporterDeclaration, NativeImporterManifest, NativeImporterResponse,
    ABI_V1, NATIVE_IMPORTER_STAGE_SOURCE,
};

#[no_mangle]
pub extern "C" fn add(a: i32, b: i32) -> i32 {
    a + b
}

#[no_mangle]
pub extern "C" fn get_value() -> i32 {
    1
}

static IMPORTER_EXTENSIONS: [NativeBytes; 1] = [NativeBytes::from_static(b"fixture")];

static IMPORTERS: [NativeImporterDeclaration; 1] = [NativeImporterDeclaration {
    id: NativeBytes::from_static(b"fixture-native"),
    algorithm_version: NativeBytes::from_static(b"1"),
    package: NativeBytes::from_static(b"fixture-package"),
    extensions: IMPORTER_EXTENSIONS.as_ptr(),
    extension_count: IMPORTER_EXTENSIONS.len(),
    stage: NATIVE_IMPORTER_STAGE_SOURCE,
    analyze: Some(analyze_fixture),
    fingerprint_salt: Some(fingerprint_fixture),
    import: Some(import_fixture),
}];

unsafe extern "C-unwind" fn analyze_fixture(request: NativeBytes) -> NativeImporterResponse {
    let request = unsafe { request_bytes(&request) };
    let request: NativeAnalyzeRequest = match decode_native_importer_message(request) {
        Ok(request) => request,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    let result = NativeAnalyzeResult {
        fingerprint_inputs: vec![format!("{}.dependency", request.source)],
        claimed_sources: Vec::new(),
    };
    match encode_native_importer_message(&result) {
        Ok(payload) => NativeImporterResponse::success(payload),
        Err(error) => NativeImporterResponse::failure(error.to_string()),
    }
}

unsafe extern "C-unwind" fn fingerprint_fixture(request: NativeBytes) -> NativeImporterResponse {
    let request = unsafe { request_bytes(&request) };
    let request: NativeFingerprintRequest = match decode_native_importer_message(request) {
        Ok(request) => request,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    let result = NativeFingerprintResult {
        salt: format!("fixture:{}", request.source),
    };
    match encode_native_importer_message(&result) {
        Ok(payload) => NativeImporterResponse::success(payload),
        Err(error) => NativeImporterResponse::failure(error.to_string()),
    }
}

unsafe extern "C-unwind" fn import_fixture(request: NativeBytes) -> NativeImporterResponse {
    let request = unsafe { request_bytes(&request) };
    let request: NativeImportRequest = match decode_native_importer_message(request) {
        Ok(request) => request,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    let output_path = std::path::Path::new(&request.cache_dir)
        .join(&request.active_profile.name)
        .join("fixture-native.bin");
    let Some(output_parent) = output_path.parent() else {
        return NativeImporterResponse::failure("fixture output has no parent");
    };
    if let Err(error) = std::fs::create_dir_all(output_parent) {
        return NativeImporterResponse::failure(error.to_string());
    }
    let source = match std::fs::read(&request.source_path) {
        Ok(source) => source,
        Err(error) => return NativeImporterResponse::failure(error.to_string()),
    };
    if let Err(error) = std::fs::write(&output_path, source) {
        return NativeImporterResponse::failure(error.to_string());
    }

    let mut fingerprint_inputs = request.fingerprint_inputs;
    fingerprint_inputs.push(format!("{}.import-dependency", request.source_path));
    let result = NativeImportResult {
        outputs: vec![NativeImportOutput {
            subasset: None,
            type_name: "FixtureNativeAsset".to_owned(),
            output_path: output_path.to_string_lossy().into_owned(),
            dependencies: request.dependencies,
        }],
        fingerprint_inputs,
    };
    match encode_native_importer_message(&result) {
        Ok(payload) => NativeImporterResponse::success(payload),
        Err(error) => NativeImporterResponse::failure(error.to_string()),
    }
}

unsafe fn request_bytes(request: &NativeBytes) -> &[u8] {
    if request.len == 0 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(request.data, request.len) }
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
    name: "test_plugin",
    version: "0.1.0",
    exports: [add, get_value],
}
