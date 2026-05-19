use crate::loader::ApiModel;
use crate::schema::TypeKind;
use crate::type_size::{field_alignment, field_size, FieldSize};

/// Warnings emitted during validation (non-fatal).
#[derive(Debug)]
pub struct ValidationWarning {
    pub message: String,
}

/// Run additional validation beyond what the loader provides.
pub fn validate(model: &ApiModel) -> Vec<ValidationWarning> {
    let mut warnings = Vec::new();

    // Check for alignment gaps in struct types.
    for ty in &model.types {
        if ty.kind != TypeKind::Struct {
            continue;
        }
        detect_alignment_gaps(&ty.name, &ty.fields, &model.types, &mut warnings);
    }

    warnings
}

/// Detect alignment gaps between fields in a struct. A gap exists when the
/// next field's natural alignment causes padding between the end of the
/// previous field and the start of the next.
fn detect_alignment_gaps(
    struct_name: &str,
    fields: &[crate::schema::FieldDesc],
    all_types: &[crate::schema::TypeDef],
    warnings: &mut Vec<ValidationWarning>,
) {
    let mut offset = 0usize;
    for field in fields {
        let align = field_alignment(&field.ty, all_types);
        let size = match field_size(&field.ty, all_types) {
            FieldSize::Fixed(n) => n,
            FieldSize::PlatformDependent => return, // can't compute offsets
        };

        if align > 0 {
            let aligned_offset = offset.div_ceil(align) * align;
            if aligned_offset > offset {
                let gap = aligned_offset - offset;
                warnings.push(ValidationWarning {
                    message: format!(
                        "struct '{}': {}-byte alignment gap before field '{}' at offset {} (aligned to {})",
                        struct_name, gap, field.name, offset, aligned_offset
                    ),
                });
            }
            offset = aligned_offset + size;
        } else {
            offset += size;
        }
    }
}

#[cfg(test)]
mod tests {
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
}
