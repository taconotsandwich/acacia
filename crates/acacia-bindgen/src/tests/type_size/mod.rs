use super::{to_screaming_snake_case, to_snake_case};

#[test]
fn to_snake_case_handles_acronyms_digits_and_pascal_case() {
    // Plain PascalCase
    assert_eq!(to_snake_case("Transform"), "transform");
    assert_eq!(to_snake_case("RigidBody"), "rigid_body");
    assert_eq!(to_snake_case("StatusCode"), "status_code");

    // Acronym run alone
    assert_eq!(to_snake_case("UI"), "ui");
    assert_eq!(to_snake_case("HTML"), "html");

    // Acronym followed by a word (at start and mid-identifier)
    assert_eq!(to_snake_case("GCHandle"), "gc_handle");
    assert_eq!(to_snake_case("UICanvas"), "ui_canvas");
    assert_eq!(to_snake_case("FfiUICanvas"), "ffi_ui_canvas");
    assert_eq!(to_snake_case("FfiUICanvasMount"), "ffi_ui_canvas_mount");

    // Trailing acronym
    assert_eq!(to_snake_case("GraphViewUI"), "graph_view_ui");
    assert_eq!(to_snake_case("RawID"), "raw_id");

    // Digits
    assert_eq!(to_snake_case("Vec3"), "vec3");
    assert_eq!(to_snake_case("Mat4"), "mat4");
    assert_eq!(to_snake_case("Render2D"), "render2_d");
}

#[test]
fn to_screaming_snake_case_uses_acronym_aware_breaks() {
    assert_eq!(to_screaming_snake_case("GCHandle"), "GC_HANDLE");
    assert_eq!(to_screaming_snake_case("FfiUICanvas"), "FFI_UI_CANVAS");
    assert_eq!(to_screaming_snake_case("GraphViewUI"), "GRAPH_VIEW_UI");
}
