use super::*;
use crate::loader::ApiModel;

#[test]
fn layout_hash_deterministic() {
    let model = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[types]]
        name = "Position"
        kind = "struct"
        layout_hash = true
        fields = [
            { name = "x", type = "f32" },
            { name = "y", type = "f32" },
            { name = "z", type = "f32" },
        ]
    "#,
    )
    .unwrap();

    let output1 = emit_layout_hashes(&model);
    let output2 = emit_layout_hashes(&model);
    assert_eq!(output1, output2);
}

#[test]
fn layout_hash_contains_component() {
    let model = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[types]]
        name = "Velocity"
        kind = "struct"
        layout_hash = true
        fields = [
            { name = "x", type = "f32" },
            { name = "y", type = "f32" },
            { name = "z", type = "f32" },
        ]
    "#,
    )
    .unwrap();

    let output = emit_layout_hashes(&model);
    assert!(output.contains("\"Velocity\""));
    assert!(output.contains("LAYOUT_HASHES"));
}

#[test]
fn different_fields_produce_different_hashes() {
    let model_a = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[types]]
        name = "A"
        kind = "struct"
        layout_hash = true
        fields = [
            { name = "x", type = "f32" },
            { name = "y", type = "f32" },
        ]
    "#,
    )
    .unwrap();

    let model_b = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"

        [[types]]
        name = "u32"
        kind = "primitive"

        [[types]]
        name = "A"
        kind = "struct"
        layout_hash = true
        fields = [
            { name = "x", type = "f32" },
            { name = "y", type = "u32" },
        ]
    "#,
    )
    .unwrap();

    let hash_a = emit_layout_hashes(&model_a);
    let hash_b = emit_layout_hashes(&model_b);
    assert_ne!(hash_a, hash_b);
}

#[test]
fn no_components_produces_empty_array() {
    let model = ApiModel::load_str(
        r#"
        [[types]]
        name = "f32"
        kind = "primitive"
    "#,
    )
    .unwrap();

    let output = emit_layout_hashes(&model);
    assert!(output.contains("LAYOUT_HASHES: &[(&str, u64)] = &[\n];"));
}
