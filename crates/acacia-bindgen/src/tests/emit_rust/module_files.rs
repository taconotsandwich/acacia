use super::*;
use std::process::Command;

#[test]
fn large_package_modules_compile_across_parts_under_the_line_cap() {
    let mut schema = String::from("[[types]]\nname = \"u32\"\nkind = \"primitive\"\n");
    for index in 0..160 {
        schema.push_str(&format!(
            "[[types]]\nname = \"Record{index}\"\nkind = \"struct\"\n\
             generate_ffi = true\nrust_module = \"audio\"\n\
             fields = [{{ name = \"value\", type = \"u32\" }}]\n"
        ));
    }
    schema.push_str(
        "[[types]]\nname = \"Pair\"\nkind = \"struct\"\n\
         generate_ffi = true\nrust_module = \"audio\"\n\
         fields = [{ name = \"first\", type = \"Record0\" }, \
                   { name = \"last\", type = \"Record159\" }]\n",
    );
    let model = ApiModel::load_str(&schema).unwrap();
    let files = emit_rust_ffi_modules(&model);
    assert!(files.len() > 1);
    let directory = tempfile::tempdir().unwrap();
    for (path, content) in &files {
        assert!(content.lines().count() <= 640, "{path}");
        let path = directory.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let source = directory.path().join("main.rs");
    std::fs::write(
        &source,
        r#"
include!("ffi_types_audio.rs");
fn main() {
    let value = FfiPair {
        first: FfiRecord0 { value: 11 },
        last: FfiRecord159 { value: 29 },
    };
    assert_eq!(value.first.value + value.last.value, 40);
}
"#,
    )
    .unwrap();
    let binary = directory
        .path()
        .join(if cfg!(windows) { "test.exe" } else { "test" });
    let output = Command::new("rustc")
        .args(["--edition=2024", "-Dwarnings"])
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(Command::new(binary).status().unwrap().success());
}
