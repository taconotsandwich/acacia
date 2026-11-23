use super::*;

#[test]
fn opaque_pointer_fields_and_callback_arguments_compile() {
    let model = ApiModel::load_str(
        r#"
[[types]]
name = "Opaque"
kind = "struct"
generate_ffi = true
fields = [{ name = "owned", type = "*mut void" }, { name = "borrowed", type = "*const void" }]
[[types]]
name = "Notify"
kind = "callback"
generate_ffi = true
fields = [{ name = "context", type = "*mut void" }]
"#,
    )
    .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("opaque.rs");
    std::fs::write(&source, emit_rust_ffi_types(&model)).unwrap();
    let output = std::process::Command::new("rustc")
        .args(["--edition=2024", "--crate-type=lib", "-Dwarnings"])
        .arg(&source)
        .arg("-o")
        .arg(directory.path().join("opaque.rlib"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
