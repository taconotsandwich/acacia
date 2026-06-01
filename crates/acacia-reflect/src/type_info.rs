use std::alloc::Layout;
use std::any::TypeId;

/// Describes the reflected structure of a single type at runtime.
///
/// A `TypeInfo` is typically constructed once per type (via a derive macro or
/// manual impl) and stored in a `&'static` reference so that every instance
/// of the type can cheaply hand it back.
pub struct TypeInfo {
    /// The human-readable name of the type (e.g. `"Transform3D"`).
    pub name: &'static str,
    /// The `std::any::TypeId` of the concrete type.
    pub type_id: TypeId,
    /// The memory layout (`size` and `align`) of the type.
    pub layout: Layout,
    /// A compile-time slice of field descriptors, one per reflected field.
    pub fields: &'static [FieldInfo],
}

/// Describes a single field within a reflected struct.
pub struct FieldInfo {
    /// The field name as it appears in source code.
    pub name: &'static str,
    /// The `std::any::TypeId` of the field's type.
    pub type_id: TypeId,
    /// Byte offset of the field from the start of the containing struct.
    pub offset: usize,
    /// Memory layout of the field's type.
    pub layout: Layout,
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem;
    use std::sync::LazyLock;

    #[repr(C)]
    struct SimpleVec {
        x: f32,
        y: f32,
        z: f32,
    }

    static SIMPLE_VEC_FIELDS: LazyLock<[FieldInfo; 3]> = LazyLock::new(|| {
        [
            FieldInfo {
                name: "x",
                type_id: TypeId::of::<f32>(),
                offset: mem::offset_of!(SimpleVec, x),
                layout: Layout::new::<f32>(),
            },
            FieldInfo {
                name: "y",
                type_id: TypeId::of::<f32>(),
                offset: mem::offset_of!(SimpleVec, y),
                layout: Layout::new::<f32>(),
            },
            FieldInfo {
                name: "z",
                type_id: TypeId::of::<f32>(),
                offset: mem::offset_of!(SimpleVec, z),
                layout: Layout::new::<f32>(),
            },
        ]
    });

    fn simple_vec_type_info() -> TypeInfo {
        TypeInfo {
            name: "SimpleVec",
            type_id: TypeId::of::<SimpleVec>(),
            layout: Layout::new::<SimpleVec>(),
            fields: &*SIMPLE_VEC_FIELDS,
        }
    }

    #[test]
    fn type_info_construction() {
        let info = simple_vec_type_info();
        assert_eq!(info.name, "SimpleVec");
        assert_eq!(info.type_id, TypeId::of::<SimpleVec>());
        assert_eq!(info.layout, Layout::new::<SimpleVec>());
    }

    #[test]
    fn field_info_offsets_match_offset_of() {
        let info = simple_vec_type_info();

        assert_eq!(info.fields[0].name, "x");
        assert_eq!(info.fields[0].offset, mem::offset_of!(SimpleVec, x));

        assert_eq!(info.fields[1].name, "y");
        assert_eq!(info.fields[1].offset, mem::offset_of!(SimpleVec, y));

        assert_eq!(info.fields[2].name, "z");
        assert_eq!(info.fields[2].offset, mem::offset_of!(SimpleVec, z));
    }

    #[test]
    fn fields_slice_length() {
        let info = simple_vec_type_info();
        assert_eq!(info.fields.len(), 3);
    }
}
