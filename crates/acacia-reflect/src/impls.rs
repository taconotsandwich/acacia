use std::alloc::Layout;
use std::any::TypeId;
use std::sync::OnceLock;

use crate::reflect::Reflect;
use crate::type_info::{FieldInfo, TypeInfo};

// ---------------------------------------------------------------------------
// Primitives (leaf types -- no fields)
// ---------------------------------------------------------------------------

macro_rules! impl_reflect_primitive {
    ($($ty:ty),*) => {
        $(
            impl Reflect for $ty {
                fn type_info() -> &'static TypeInfo {
                    static INFO: OnceLock<TypeInfo> = OnceLock::new();
                    INFO.get_or_init(|| TypeInfo {
                        name: std::any::type_name::<$ty>(),
                        type_id: TypeId::of::<$ty>(),
                        layout: Layout::new::<$ty>(),
                        fields: &[],
                    })
                }

                fn field(&self, _name: &str) -> Option<&dyn Reflect> {
                    None
                }

                fn field_mut(&mut self, _name: &str) -> Option<&mut dyn Reflect> {
                    None
                }

                fn type_name(&self) -> &'static str {
                    std::any::type_name::<$ty>()
                }
            }
        )*
    };
}

impl_reflect_primitive!(f32, f64, i8, i16, i32, i64, u8, u16, u32, u64, usize, bool);

impl Reflect for String {
    fn type_info() -> &'static TypeInfo {
        static INFO: OnceLock<TypeInfo> = OnceLock::new();
        INFO.get_or_init(|| TypeInfo {
            name: "String",
            type_id: TypeId::of::<String>(),
            layout: Layout::new::<String>(),
            fields: &[],
        })
    }

    fn field(&self, _name: &str) -> Option<&dyn Reflect> {
        None
    }

    fn field_mut(&mut self, _name: &str) -> Option<&mut dyn Reflect> {
        None
    }

    fn type_name(&self) -> &'static str {
        "alloc::string::String"
    }
}

// ---------------------------------------------------------------------------
// glam types (with x/y/z/w field access)
// ---------------------------------------------------------------------------

macro_rules! impl_reflect_glam {
    ($ty:ty, $($field:ident),+) => {
        impl Reflect for $ty {
            fn type_info() -> &'static TypeInfo {
                static INFO: OnceLock<TypeInfo> = OnceLock::new();
                static FIELDS: OnceLock<Vec<FieldInfo>> = OnceLock::new();
                let fields = FIELDS.get_or_init(|| {
                    vec![
                        $(
                            FieldInfo {
                                name: stringify!($field),
                                type_id: TypeId::of::<f32>(),
                                offset: std::mem::offset_of!($ty, $field),
                                layout: Layout::new::<f32>(),
                            },
                        )+
                    ]
                });
                INFO.get_or_init(|| TypeInfo {
                    name: std::any::type_name::<$ty>(),
                    type_id: TypeId::of::<$ty>(),
                    layout: Layout::new::<$ty>(),
                    fields,
                })
            }

            fn field(&self, name: &str) -> Option<&dyn Reflect> {
                match name {
                    $(stringify!($field) => Some(&self.$field),)+
                    _ => None,
                }
            }

            fn field_mut(&mut self, name: &str) -> Option<&mut dyn Reflect> {
                match name {
                    $(stringify!($field) => Some(&mut self.$field),)+
                    _ => None,
                }
            }

            fn type_name(&self) -> &'static str {
                std::any::type_name::<$ty>()
            }
        }
    };
}

impl_reflect_glam!(glam::Vec2, x, y);
impl_reflect_glam!(glam::Vec3, x, y, z);
// Vec4 and Quat use SIMD internally on some platforms, so fields are accessed
// through Deref rather than as direct struct fields. Implement manually.

macro_rules! impl_reflect_glam_deref {
    ($ty:ty, $($field:ident => $idx:expr),+) => {
        impl Reflect for $ty {
            fn type_info() -> &'static TypeInfo {
                static INFO: OnceLock<TypeInfo> = OnceLock::new();
                static FIELDS: OnceLock<Vec<FieldInfo>> = OnceLock::new();
                let fields = FIELDS.get_or_init(|| {
                    vec![
                        $(
                            FieldInfo {
                                name: stringify!($field),
                                type_id: TypeId::of::<f32>(),
                                offset: $idx * std::mem::size_of::<f32>(),
                                layout: Layout::new::<f32>(),
                            },
                        )+
                    ]
                });
                INFO.get_or_init(|| TypeInfo {
                    name: std::any::type_name::<$ty>(),
                    type_id: TypeId::of::<$ty>(),
                    layout: Layout::new::<$ty>(),
                    fields,
                })
            }

            fn field(&self, name: &str) -> Option<&dyn Reflect> {
                match name {
                    $(stringify!($field) => Some(&self.$field),)+
                    _ => None,
                }
            }

            fn field_mut(&mut self, name: &str) -> Option<&mut dyn Reflect> {
                match name {
                    $(stringify!($field) => Some(&mut self.$field),)+
                    _ => None,
                }
            }

            fn type_name(&self) -> &'static str {
                std::any::type_name::<$ty>()
            }
        }
    };
}

impl_reflect_glam_deref!(glam::Vec4, x => 0, y => 1, z => 2, w => 3);
impl_reflect_glam_deref!(glam::Quat, x => 0, y => 1, z => 2, w => 3);

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitive_type_name() {
        assert_eq!(42_f32.type_name(), "f32");
        assert_eq!(true.type_name(), "bool");
        assert_eq!(0_u64.type_name(), "u64");
    }

    #[test]
    fn primitive_has_no_fields() {
        assert!(42_f32.field("x").is_none());
        assert!(true.field("value").is_none());
    }

    #[test]
    fn primitive_type_info_fields_empty() {
        let info = f32::type_info();
        assert!(info.fields.is_empty());
        assert_eq!(info.layout, Layout::new::<f32>());
    }

    #[test]
    fn string_type_info() {
        let info = String::type_info();
        assert_eq!(info.name, "String");
        assert!(info.fields.is_empty());
    }

    #[test]
    fn vec3_field_access() {
        let v = glam::Vec3::new(1.0, 2.0, 3.0);
        let x = v.field("x").expect("x field exists");
        let y = v.field("y").expect("y field exists");
        let z = v.field("z").expect("z field exists");

        assert_eq!(x.type_name(), "f32");
        assert_eq!(y.type_name(), "f32");
        assert_eq!(z.type_name(), "f32");
        assert!(v.field("w").is_none());
    }

    #[test]
    fn vec3_field_mut() {
        let mut v = glam::Vec3::new(1.0, 2.0, 3.0);

        // Downcast through Reflect to mutate
        let y = v.field_mut("y").expect("y field exists");
        // We know it's an f32 behind the dyn Reflect
        let y_ptr = y as *mut dyn Reflect as *mut f32;
        unsafe { *y_ptr = 99.0 };

        assert_eq!(v.y, 99.0);
    }

    #[test]
    fn vec3_type_info() {
        let info = glam::Vec3::type_info();
        assert_eq!(info.fields.len(), 3);
        assert_eq!(info.fields[0].name, "x");
        assert_eq!(info.fields[1].name, "y");
        assert_eq!(info.fields[2].name, "z");
    }

    #[test]
    fn vec2_field_count() {
        let info = glam::Vec2::type_info();
        assert_eq!(info.fields.len(), 2);
    }

    #[test]
    fn vec4_field_count() {
        let info = glam::Vec4::type_info();
        assert_eq!(info.fields.len(), 4);
        assert_eq!(info.fields[3].name, "w");
    }

    #[test]
    fn quat_field_access() {
        let q = glam::Quat::from_xyzw(0.0, 0.0, 0.0, 1.0);
        assert!(q.field("x").is_some());
        assert!(q.field("y").is_some());
        assert!(q.field("z").is_some());
        assert!(q.field("w").is_some());
        assert!(q.field("bogus").is_none());
    }

    #[test]
    fn quat_type_info() {
        let info = glam::Quat::type_info();
        assert_eq!(info.fields.len(), 4);
    }

    #[test]
    fn type_name_matches_std() {
        let v = glam::Vec3::ZERO;
        assert_eq!(v.type_name(), std::any::type_name::<glam::Vec3>());
    }
}
