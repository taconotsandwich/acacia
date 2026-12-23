use super::*;

#[test]
fn declaration_payload_rejects_plugin_authored_provenance() {
    const PAYLOAD: &[u8] = br#"{
        "metadata":{
            "id":"fixture-native",
            "algorithm_version":"1",
            "package":"fixture-package",
            "extensions":["fixture"],
            "stage":"source"
        },
        "settings_schema":{},
        "engine_identity":"plugin-authored",
        "implementation":{"kind":"built_in"}
    }"#;

    let error = decode_declaration(NativeBytes::from_static(PAYLOAD))
        .expect_err("native declaration cannot carry host provenance");

    assert!(error.contains("unknown field"));
}

#[test]
fn validate_manifest_rejects_excessive_importer_count() {
    let library = Arc::new(LoadedLibrary::test_stub("stub"));
    let manifest = NativeImporterManifest {
        abi_version: NATIVE_IMPORTER_ABI,
        importers: core::ptr::null(),
        importer_count: MAX_IMPORTER_COUNT + 1,
        release_response: None,
    };
    let error = validate_manifest(
        library,
        manifest,
        "engine-test".to_owned(),
        "pkg".to_owned(),
        acacia_asset::Sha256Digest::from_bytes([0u8; 32]),
    )
    .expect_err("excessive importer_count must be rejected");
    assert!(
        matches!(
            error,
            DylibError::InvalidNativeImporterCapability { ref reason, .. }
                if reason.contains("exceeds limit")
        ),
        "{error}"
    );
}

#[derive(Default)]
struct RefusingImporter;

impl Importer for RefusingImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "test.refusing",
            "1",
            "refusing-package",
            ["Refuse"],
            acacia_asset::ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        ImporterSettingsSchema::empty()
    }

    fn validate_settings(&self, _request: &ImportValidateSettingsRequest) -> Result<(), AssetRegistryError> {
        Err(AssetRegistryError::Import("refusing every setting".to_owned()))
    }

    fn analyze(&self, _request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        Err(AssetRegistryError::Import("refusing to analyze".to_owned()))
    }

    fn execute(
        &self,
        _request: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        Err(AssetRegistryError::Import("refusing to execute".to_owned()))
    }
}

static REFUSING: NativeImporterExport<RefusingImporter> = NativeImporterExport::new();

fn load_refusing() -> LoadedNativeImporter {
    let mut importers = validate_manifest(
        Arc::new(LoadedLibrary::test_stub("refusing")),
        REFUSING.manifest(),
        "engine-test".to_owned(),
        "refusing-package".to_owned(),
        acacia_asset::Sha256Digest::from_bytes([0u8; 32]),
    )
    .expect("the host accepts an exported manifest");
    assert_eq!(importers.len(), 1);
    importers.remove(0)
}

#[test]
fn exported_manifest_declares_its_one_importer_from_metadata_once() {
    let manifest = REFUSING.manifest();
    assert_eq!(manifest.abi_version, NATIVE_IMPORTER_ABI);
    assert_eq!(manifest.importer_count, 1);
    assert!(manifest.release_response.is_some());
    assert!(
        core::ptr::eq(manifest.importers, REFUSING.manifest().importers),
        "the declaration is built on the first call and kept"
    );

    let declared = ImporterDeclaration::from_importer(&RefusingImporter).expect("a valid declaration");
    let loaded = load_refusing();
    assert_eq!(loaded.catalog_entry().metadata(), declared.metadata());
    assert_eq!(loaded.catalog_entry().metadata().extensions, ["refuse"]);
}

#[test]
fn exported_importer_answers_the_host_with_its_own_errors() {
    let error = load_refusing()
        .validate_settings(&ImportValidateSettingsRequest {
            settings: acacia_asset::ImporterSettings::empty(),
        })
        .expect_err("the importer refuses every setting");
    assert!(error.to_string().contains("refusing every setting"), "{error}");
}

#[test]
fn exported_callback_refuses_a_request_it_cannot_decode() {
    let manifest = REFUSING.manifest();
    // SAFETY: an exported manifest points at one declaration that lives as
    // long as the program.
    let invoke = unsafe { (*manifest.importers).invoke }.expect("an exported declaration has a callback");
    // SAFETY: the request bytes are static, so they outlive the call.
    let response = unsafe { invoke(NativeBytes::from_static(b"not a request")) };
    let payload = copy_response_payload(&response);
    // SAFETY: the response comes from the exported callback and is released
    // once, after its payload is copied.
    unsafe { release_owned_native_importer_response(response) };

    assert_eq!(response.status, NATIVE_IMPORTER_RESPONSE_ERROR);
    let message = String::from_utf8(payload.expect("a readable payload")).expect("a UTF-8 message");
    assert!(!message.is_empty());
}
