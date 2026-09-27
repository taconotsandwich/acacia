use super::*;

fn model() -> ApiModel {
    ApiModel::load_str(r#"
[[types]]
name = "u8"
kind = "primitive"
[[types]]
name = "u32"
kind = "primitive"
[[types]]
name = "f32"
kind = "primitive"
[[types]]
name = "Table"
kind = "struct"
generate_ffi = true
fields = [{ name = "tag", type = "u8" }, { name = "process", type = "Process" }, { name = "release", type = "Release" }]
[[types]]
name = "Outer"
kind = "struct"
generate_ffi = true
fields = [{ name = "table", type = "Table" }]
[[types]]
name = "Process"
kind = "callback"
generate_ffi = true
returns = "u32"
fields = [{ name = "context", type = "*mut u8" }, { name = "format", type = "*const Format" }]
[[types]]
name = "Release"
kind = "callback"
generate_ffi = true
fields = [{ name = "context", type = "*mut u8" }]
[[types]]
name = "Format"
kind = "struct"
generate_ffi = true
fields = [{ name = "frames", type = "u32" }, { name = "scale", type = "f32" }]
[[types]]
name = "ValueTable"
kind = "struct"
generate_ffi = true
fields = [{ name = "copy", type = "CopyTable" }]
[[types]]
name = "CopyTable"
kind = "callback"
generate_ffi = true
returns = "ValueTable"
fields = [{ name = "table", type = "ValueTable" }]
"#).unwrap()
}

#[test]
fn callback_descriptors_have_pointer_layouts_and_managed_pointer_fields() {
    let model = model();
    assert_eq!(
        field_size("Process", &model.types),
        FieldSize::PlatformDependent
    );
    assert_eq!(
        field_size("Table", &model.types),
        FieldSize::PlatformDependent
    );
    let managed = crate::emit_csharp::emit_csharp_ffi_types(&model)
        .remove(0)
        .1;
    assert!(managed.contains("public IntPtr Process;"));
    assert!(managed.contains("public IntPtr Release;"));
    let web = crate::emit_web_bridge::emit_web_bridge_c(&model);
    assert!(web.contains("typedef uint32_t acacia_process_t;"));
    assert!(
        ApiModel::load_str(
            r#"
[[types]]
name = "Callback"
kind = "callback"
returns = "Unknown"
"#
        )
        .is_err()
    );
}

#[cfg(unix)]
#[test]
fn generated_callbacks_execute_in_both_directions_between_c_and_rust() {
    use std::process::Command;
    let directory = tempfile::tempdir().unwrap();
    let model = model();
    let header = crate::emit_c_header::emit_c_header(&model);
    let source = directory.path().join("callbacks.c");
    std::fs::write(
        &source,
        format!(
            "{header}\n{}",
            r#"
static uint32_t ACACIA_CALL native_process(uint8_t *context, const acacia_format *format) {
    uint32_t result = *context + format->frames;
    *context += 2;
    return result;
}
size_t table_size(void) { return sizeof(acacia_table); }
uint32_t invoke_rust(acacia_table *table, uint8_t *context) {
    const acacia_format format = {3, 2.0f};
    if (table->tag != 7 || table->release != NULL) return 0;
    return table->process(context, &format);
}
void install_native(acacia_table *table) { table->process = native_process; }
"#
        ),
    )
    .unwrap();
    let object = directory.path().join("callbacks.o");
    let output = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()))
        .args(["-std=c11", "-pedantic-errors", "-Werror", "-fPIC", "-c"])
        .arg(&source)
        .arg("-o")
        .arg(&object)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let source = directory.path().join("probe.rs");
    std::fs::write(
        &source,
        format!(
            "{}\n{}",
            emit_rust_ffi_types(&model),
            r#"
extern "C" {
    fn table_size() -> usize;
    fn invoke_rust(table: *mut FfiTable, context: *mut u8) -> u32;
    fn install_native(table: *mut FfiTable);
}
unsafe extern "C" fn process(context: *mut u8, format: *const FfiFormat) -> u32 {
    let result = ((*context as u32 + (*format).frames) as f32 * (*format).scale) as u32;
    *context += 1;
    result
}
fn main() {
    let mut table = FfiTable { tag: 7, process: Some(process), release: None };
    let mut context = 5;
    unsafe {
        assert_eq!(table_size(), std::mem::size_of::<FfiTable>());
        assert_eq!(invoke_rust(&mut table, &mut context), 16);
        assert_eq!(context, 6);
        install_native(&mut table);
        assert_eq!(table.process.unwrap()(&mut context, &FfiFormat { frames: 4, scale: 1.0 }), 10);
        assert_eq!(context, 8);
    }
}
"#
        ),
    )
    .unwrap();
    let binary = directory.path().join("probe");
    let output = Command::new("rustc")
        .args(["--edition=2021", "-Dwarnings", "-C"])
        .arg(format!("link-arg={}", object.display()))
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
    let output = Command::new(binary).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
