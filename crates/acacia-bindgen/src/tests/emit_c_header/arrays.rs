use super::*;
use std::io::Write;
use std::process::{Command, Stdio};

pub(super) fn compile_c(source: &str) {
    let compiler = std::env::var_os("CC").unwrap_or_else(|| "cc".into());
    let mut child = Command::new(compiler)
        .args([
            "-std=c11",
            "-pedantic-errors",
            "-Werror",
            "-fsyntax-only",
            "-x",
            "c",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("C header validation requires a C11 compiler (set CC if needed)");
    child.stdin.take().unwrap().write_all(source.as_bytes()).unwrap();
    let output = child.wait_with_output().expect("wait for C header validation");
    assert!(
        output.status.success(),
        "generated C header failed compilation/layout checks:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn workspace_header_compiles_with_native_ui_layouts() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = ApiModel::load_workspace(&root).unwrap();
    let header = emit_c_header(&model);
    compile_c(&format!(
        "{header}\n{}",
        r#"
_Static_assert(sizeof(acacia_ffi_ui_canvas) == 88, "UI canvas ABI size");
_Static_assert(sizeof(acacia_audio_play_options) == 136, "audio playback ABI size");
_Static_assert(offsetof(acacia_audio_play_options, tempo) == 96, "audio tempo offset");
_Static_assert(offsetof(acacia_audio_play_options, time_stretch_quality) == 104, "audio quality offset");
_Static_assert(offsetof(acacia_audio_play_options, listener_mask) == 105, "audio listener mask offset");
_Static_assert(offsetof(acacia_audio_play_options, listener_blend) == 106, "audio listener blend offset");
_Static_assert(sizeof(acacia_audio_placement) == 24, "audio placement ABI size");
_Static_assert(offsetof(acacia_audio_play_options, placement) == 112, "audio placement offset");
_Static_assert(sizeof(((acacia_ffi_ui_canvas *)0)->document_id) == 16, "document UUID width");
_Static_assert(offsetof(acacia_ffi_ui_canvas, render_mode) == 16, "field after UUID");
_Static_assert(offsetof(acacia_ffi_ui_canvas, target_window) == 24, "alignment after UUID");
_Static_assert(offsetof(acacia_ffi_ui_canvas, integer_scale) == 86, "integer scale offset");
_Static_assert(offsetof(acacia_ffi_ui_canvas, frame_mode) == 87, "frame mode offset");
_Static_assert(sizeof(acacia_ffi_text_renderer) == 56, "world text ABI size");
_Static_assert(sizeof(((acacia_ffi_text_renderer *)0)->font_id) == 16, "font UUID width");
_Static_assert(offsetof(acacia_ffi_text_renderer, font_size) == 16, "font size offset");
_Static_assert(offsetof(acacia_ffi_text_renderer, color) == 20, "color offset");
_Static_assert(offsetof(acacia_ffi_text_renderer, pixels_per_unit) == 44, "text scale offset");
_Static_assert(offsetof(acacia_ffi_text_renderer, raster_mode) == 52, "raster mode offset");
_Static_assert(sizeof(acacia_camera2_d) == 128, "Camera2D ABI size");
_Static_assert(offsetof(acacia_camera2_d, upscale_filter) == 120, "Camera2D upscale_filter offset");
_Static_assert(offsetof(acacia_camera2_d, smooth_camera) == 121, "Camera2D smooth_camera offset");
acacia_handle_state read_handle_state(uint64_t handle) {
    return acacia_asset_handle_state(handle);
}
"#
    ));
}

#[test]
fn fixed_array_elements_preserve_primitive_and_struct_alignment() {
    let model = ApiModel::load_str(
        r#"
[[types]]
name = "u8"
kind = "primitive"
[[types]]
name = "f32"
kind = "primitive"
[[types]]
name = "Vec3"
kind = "struct"
fields = [{ name = "x", type = "f32" }, { name = "y", type = "f32" }, { name = "z", type = "f32" }]
[[types]]
name = "ArrayFields"
kind = "struct"
fields = [
    { name = "tag", type = "u8" },
    { name = "samples", type = "[f32; 8]" },
    { name = "positions", type = "[Vec3; 2]" },
    { name = "tail", type = "u8" },
]
"#,
    )
    .unwrap();
    compile_c(&format!(
        "#include <stddef.h>\n{}\n{}",
        emit_c_header(&model),
        r#"
_Static_assert(sizeof(acacia_array_fields) == 64, "array struct ABI size");
_Static_assert(offsetof(acacia_array_fields, samples) == 4, "primitive alignment");
_Static_assert(sizeof(((acacia_array_fields *)0)->samples) == 32, "float array width");
_Static_assert(offsetof(acacia_array_fields, positions) == 36, "struct array alignment");
_Static_assert(sizeof(((acacia_array_fields *)0)->positions) == 24, "struct array width");
_Static_assert(offsetof(acacia_array_fields, tail) == 60, "field after arrays");
float read_array_elements(const acacia_array_fields *value) {
    return value->samples[7] + value->positions[1].z;
}
"#
    ));
}
