use crate::loader::ApiModel;
use crate::schema::TypeKind;
use crate::type_size::{FieldSize, field_alignment, field_size};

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
#[path = "tests/validate/mod.rs"]
mod tests;
