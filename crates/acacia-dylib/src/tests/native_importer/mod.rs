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
