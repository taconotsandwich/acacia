use super::*;

#[test]
fn locked_wasm_bindgen_requires_one_exact_version() {
    let lock = r#"
version = 4

[[package]]
name = "wasm-bindgen"
version = "0.2.126"
"#;
    assert_eq!(locked_wasm_bindgen_version(lock).unwrap(), "0.2.126");
    assert!(locked_wasm_bindgen_version("version = 4").is_err());
    assert!(
        locked_wasm_bindgen_version(
            r#"
version = 4
[[package]]
name = "wasm-bindgen"
version = "0.2.125"
[[package]]
name = "wasm-bindgen"
version = "0.2.126"
"#
        )
        .is_err()
    );
}

#[test]
fn artifact_commands_reject_positional_arguments() {
    assert!(require_no_args("acceptance-wasm-bindgen", &[]).is_ok());
    assert!(require_no_args("acceptance-wasm-bindgen", &["extra".to_owned()]).is_err());
}
