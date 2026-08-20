use super::*;
use crate::loader::ApiModel;

#[test]
fn alignment_gap_detected() {
    // u8 followed by f32 creates a 3-byte gap due to f32's 4-byte alignment.
    let model = ApiModel::load_str(
        r#"
        [[types]]
        name = "u8"
        kind = "primitive"

        [[types]]
        name = "f32"
        kind = "primitive"

        [[types]]
        name = "GappyStruct"
        kind = "struct"
        fields = [
            { name = "flag", type = "u8" },
            { name = "value", type = "f32" },
        ]
    "#,
    )
    .unwrap();

    let warnings = validate(&model);
    assert!(!warnings.is_empty(), "should detect alignment gap");
    assert!(
        warnings[0].message.contains("alignment gap"),
        "warning should mention alignment gap: {}",
        warnings[0].message
    );
    assert!(warnings[0].message.contains("GappyStruct"));
    assert!(warnings[0].message.contains("value"));
}

#[test]
fn no_gap_for_aligned_struct() {
    // f32, f32, f32 -- no gaps since all fields are 4-byte aligned.
    let model = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[types]]
        name = "AlignedStruct"
        kind = "struct"
        fields = [
            { name = "x", type = "f32" },
            { name = "y", type = "f32" },
            { name = "z", type = "f32" },
        ]
    "#,
    )
    .unwrap();

    let warnings = validate(&model);
    assert!(
        warnings.is_empty(),
        "no alignment gaps expected, got: {:?}",
        warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
    );
}
