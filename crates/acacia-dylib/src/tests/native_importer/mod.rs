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
