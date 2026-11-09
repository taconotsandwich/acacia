use super::*;
use crate::loader::ApiModel;

#[cfg(unix)]
mod arrays;
#[cfg(unix)]
mod dependencies;
mod frozen_particles;

fn test_model() -> ApiModel {
    ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[types]]
        name = "u64"
        kind = "primitive"

        [[types]]
        name = "u8"
        kind = "primitive"

        [[types]]
        name = "i32"
        kind = "primitive"

        [[types]]
        name = "Entity"
        kind = "struct"
        fields = [
            { name = "bits", type = "u64" },
        ]

        [[types]]
        name = "Vec3"
        kind = "struct"
        fields = [
            { name = "x", type = "f32" },
            { name = "y", type = "f32" },
            { name = "z", type = "f32" },
        ]

        [[types]]
        name = "StatusCode"
        kind = "enum"
        variants = ["Ok", "EntityDead"]

        [[functions]]
        name = "acacia_entity_create"
        returns = "Entity"
        params = []

        [[functions]]
        name = "acacia_entity_destroy"
        returns = "StatusCode"
        params = [
            { name = "entity", type = "Entity" },
        ]
    "#,
    )
    .unwrap()
}

#[test]
fn snapshot_c_header() {
    let output = emit_c_header(&test_model());
    insta::assert_snapshot!(output);
}

#[test]
fn include_guard() {
    let output = emit_c_header(&test_model());
    assert!(output.contains("#ifndef ACACIA_H"));
    assert!(output.contains("#define ACACIA_H"));
    assert!(output.contains("#endif"));
}

#[test]
fn extern_c_guard() {
    let output = emit_c_header(&test_model());
    assert!(output.contains("extern \"C\""));
}

#[test]
fn struct_uses_stdint() {
    let output = emit_c_header(&test_model());
    assert!(output.contains("uint64_t"));
    assert!(output.contains("float"));
}

#[test]
fn enum_uses_upper_snake() {
    let output = emit_c_header(&test_model());
    assert!(output.contains("ACACIA_STATUS_CODE_OK"));
    assert!(output.contains("ACACIA_STATUS_CODE_ENTITY_DEAD"));
}

#[test]
fn void_params_in_c() {
    let output = emit_c_header(&test_model());
    assert!(output.contains("acacia_entity_create(void)"));
}

#[test]
fn const_pointer_to_const_pointer_has_valid_c_type() {
    assert_eq!(
        rust_type_to_c("*const *const u8", &ApiModel::default()),
        "const uint8_t* const*"
    );
}

#[test]
fn function_pointer_param_names_the_pointer_and_compiles() {
    let model = ApiModel::load_str(
        r#"
        [[types]]
        name = "u8"
        kind = "primitive"

        [[types]]
        name = "u64"
        kind = "primitive"

        [[types]]
        name = "i32"
        kind = "primitive"

        [[functions]]
        name = "acacia_listen"
        returns = "u64"
        params = [
            { name = "mode", type = "u8" },
            { name = "callback", type = "fn(u64, i32) -> u8" },
        ]
    "#,
    )
    .unwrap();
    let output = emit_c_header(&model);
    assert!(
        output.contains(
            "uint64_t acacia_listen(uint8_t mode, uint8_t (*callback)(uint64_t, int32_t));"
        ),
        "{output}"
    );
    #[cfg(unix)]
    arrays::compile_c(&format!(
        "{output}\n{}",
        r#"
static uint8_t on_event(uint64_t context, int32_t user) {
    return (uint8_t)(context + (uint64_t)user);
}
uint64_t listen(void) {
    return acacia_listen(0, on_event);
}
"#
    ));
}
