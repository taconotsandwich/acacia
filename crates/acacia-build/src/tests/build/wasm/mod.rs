use super::*;

#[cfg(unix)]
mod control;

fn wasm_with_exports(exports: &[(&str, u8)]) -> Vec<u8> {
    let mut export_section = Vec::new();
    push_var_u32(&mut export_section, exports.len() as u32);
    for (name, kind) in exports {
        push_var_u32(&mut export_section, name.len() as u32);
        export_section.extend_from_slice(name.as_bytes());
        export_section.push(*kind);
        export_section.push(0);
    }

    let mut wasm = b"\0asm\x01\0\0\0".to_vec();
    wasm.push(7);
    push_var_u32(&mut wasm, export_section.len() as u32);
    wasm.extend(export_section);
    wasm
}

fn push_var_u32(output: &mut Vec<u8>, mut value: u32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        output.push(byte);
        if value == 0 {
            break;
        }
    }
}

#[test]
fn release_wasm_bindgen_omits_typescript_declarations() {
    assert!(wasm_bindgen_profile_args(BuildProfile::Dev).is_empty());
    assert_eq!(wasm_bindgen_profile_args(BuildProfile::Release), &["--no-typescript"]);
}

#[test]
fn wasm_export_parser_finds_the_exact_web_entry_function() {
    let wasm = wasm_with_exports(&[
        ("memory", 2),
        (REQUIRED_WEB_ENTRY_EXPORT, 0),
        ("acacia_web_bridge_alloc", 0),
    ]);

    let exports = wasm_function_exports(&wasm).unwrap();

    assert_eq!(exports, [REQUIRED_WEB_ENTRY_EXPORT, "acacia_web_bridge_alloc"]);
}

#[test]
fn wasm_export_parser_does_not_accept_a_similar_or_non_function_export() {
    let similar = wasm_with_exports(&[("acacia_runtime_run_web_extra", 0)]);
    let wrong_kind = wasm_with_exports(&[(REQUIRED_WEB_ENTRY_EXPORT, 1)]);

    assert!(
        !wasm_function_exports(&similar)
            .unwrap()
            .iter()
            .any(|name| name == REQUIRED_WEB_ENTRY_EXPORT)
    );
    assert!(
        !wasm_function_exports(&wrong_kind)
            .unwrap()
            .iter()
            .any(|name| name == REQUIRED_WEB_ENTRY_EXPORT)
    );
}

#[test]
fn wasm_export_parser_does_not_accept_the_name_from_a_custom_section() {
    let mut custom_section = Vec::new();
    push_var_u32(&mut custom_section, 7);
    custom_section.extend_from_slice(b"payload");
    custom_section.extend_from_slice(REQUIRED_WEB_ENTRY_EXPORT.as_bytes());
    let mut wasm = b"\0asm\x01\0\0\0".to_vec();
    wasm.push(0);
    push_var_u32(&mut wasm, custom_section.len() as u32);
    wasm.extend(custom_section);

    assert!(
        wasm.windows(REQUIRED_WEB_ENTRY_EXPORT.len())
            .any(|window| window == REQUIRED_WEB_ENTRY_EXPORT.as_bytes())
    );
    assert!(wasm_function_exports(&wasm).unwrap().is_empty());
}

#[test]
fn wasm_export_parser_rejects_truncation_overflow_and_duplicate_sections() {
    let mut truncated = wasm_with_exports(&[(REQUIRED_WEB_ENTRY_EXPORT, 0)]);
    truncated.pop();
    assert!(matches!(
        wasm_function_exports(&truncated),
        Err(WasmInspectError::TruncatedBinary)
    ));

    let overflow = b"\0asm\x01\0\0\0\x07\x80\x80\x80\x80\x10".to_vec();
    assert!(matches!(
        wasm_function_exports(&overflow),
        Err(WasmInspectError::VarU32Overflow)
    ));

    let section = wasm_with_exports(&[(REQUIRED_WEB_ENTRY_EXPORT, 0)]).split_off(8);
    let mut duplicate = b"\0asm\x01\0\0\0".to_vec();
    duplicate.extend_from_slice(&section);
    duplicate.extend_from_slice(&section);
    assert!(matches!(
        wasm_function_exports(&duplicate),
        Err(WasmInspectError::DuplicateExportSection)
    ));
}

#[test]
fn missing_web_entry_reports_the_package_contract() {
    let directory = tempfile::tempdir().unwrap();
    let artifact = directory.path().join("game.wasm");
    std::fs::write(&artifact, wasm_with_exports(&[("memory", 2)])).unwrap();

    let error = require_web_entry_export(&artifact).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Web(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::WebBuildError::MissingWebEntryExport { path, export }
                        if *path == artifact && *export == REQUIRED_WEB_ENTRY_EXPORT
                )
        ),
        "unexpected error: {error:?}"
    );
    let message = error.to_string();
    assert!(message.contains("include `acacia-window`"));
}

#[test]
#[ignore = "requires ACACIA_RUNTIME_WASM_ARTIFACT to name a freshly generated bindgen wasm \
            artifact; no verifier step sets it yet"]
fn built_runtime_web_artifact_has_the_exact_function_export() {
    let artifact = std::env::var_os("ACACIA_RUNTIME_WASM_ARTIFACT")
        .expect("ACACIA_RUNTIME_WASM_ARTIFACT must name the built runtime wasm artifact");

    require_web_entry_export(Path::new(&artifact))
        .expect("the built runtime wasm artifact must expose the browser entry function");
}
