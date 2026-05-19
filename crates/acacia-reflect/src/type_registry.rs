use std::any::TypeId;
use std::collections::HashMap;

use crate::reflect::Reflect;
use crate::type_info::TypeInfo;

/// Maps `TypeId` to `&'static TypeInfo` for types that implement `Reflect`.
pub struct TypeRegistry {
    by_type_id: HashMap<TypeId, &'static TypeInfo>,
}

impl TypeRegistry {
    pub fn new() -> Self {
        Self {
            by_type_id: HashMap::new(),
        }
    }

    /// Register a type that implements `Reflect`. Idempotent -- re-registering
    /// the same type is a no-op.
    pub fn register<T: Reflect>(&mut self) {
        let info = T::type_info();
        self.by_type_id.entry(info.type_id).or_insert(info);
    }

    /// Look up type info by concrete Rust type.
    pub fn get_type_info<T: 'static>(&self) -> Option<&'static TypeInfo> {
        self.by_type_id.get(&TypeId::of::<T>()).copied()
    }

    /// Look up type info by a runtime `TypeId`.
    pub fn get_type_info_by_id(&self, id: TypeId) -> Option<&'static TypeInfo> {
        self.by_type_id.get(&id).copied()
    }
}

impl Default for TypeRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::Layout;
    use std::sync::OnceLock;

    struct TestType;

    impl Reflect for TestType {
        fn type_info() -> &'static TypeInfo {
            static INFO: OnceLock<TypeInfo> = OnceLock::new();
            INFO.get_or_init(|| TypeInfo {
                name: "TestType",
                type_id: TypeId::of::<TestType>(),
                layout: Layout::new::<TestType>(),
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
            "TestType"
        }
    }

    struct AnotherType;

    impl Reflect for AnotherType {
        fn type_info() -> &'static TypeInfo {
            static INFO: OnceLock<TypeInfo> = OnceLock::new();
            INFO.get_or_init(|| TypeInfo {
                name: "AnotherType",
                type_id: TypeId::of::<AnotherType>(),
                layout: Layout::new::<AnotherType>(),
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
            "AnotherType"
        }
    }

    #[test]
    fn register_and_retrieve() {
        let mut registry = TypeRegistry::new();
        registry.register::<TestType>();

        let info = registry.get_type_info::<TestType>();
        assert!(info.is_some());
        assert_eq!(info.unwrap().name, "TestType");
        assert_eq!(info.unwrap().type_id, TypeId::of::<TestType>());
    }

    #[test]
    fn get_unknown_returns_none() {
        let registry = TypeRegistry::new();

        assert!(registry.get_type_info::<TestType>().is_none());
        assert!(registry
            .get_type_info_by_id(TypeId::of::<AnotherType>())
            .is_none());
    }

    #[test]
    fn register_is_idempotent() {
        let mut registry = TypeRegistry::new();
        registry.register::<TestType>();
        registry.register::<TestType>();

        let info = registry.get_type_info::<TestType>();
        assert!(info.is_some());
        assert_eq!(info.unwrap().name, "TestType");
    }
}
