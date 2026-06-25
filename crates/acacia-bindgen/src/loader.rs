use std::collections::HashSet;
use std::path::Path;

use crate::schema::*;

pub const DEFAULT_NAMESPACE: &str = "Acacia.Engine";

/// Return the effective namespace for an item, falling back to the default.
pub fn resolve_namespace(ns: &str) -> &str {
    if ns.is_empty() {
        DEFAULT_NAMESPACE
    } else {
        ns
    }
}

/// Map a dotted namespace to a subfolder path relative to the output root.
///
/// `"Acacia.Engine"` -> `"Engine"`, `"Acacia.Engine.Physics"` -> `"Engine/Physics"`.
pub fn namespace_to_subfolder(ns: &str) -> String {
    let ns = resolve_namespace(ns);
    ns.strip_prefix("Acacia.").unwrap_or(ns).replace('.', "/")
}

/// Errors from loading and validating API descriptors.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("failed to parse {path}: {source}")]
    Parse {
        path: String,
        source: toml::de::Error,
    },
    #[error("duplicate function name: {0}")]
    DuplicateFunction(String),
    #[error("duplicate type name: {0}")]
    DuplicateType(String),
    #[error("duplicate managed component id: {0}")]
    DuplicateManagedComponentId(u32),
    #[error("duplicate managed component name: {0}")]
    DuplicateManagedComponentName(String),
    #[error("undefined type reference: {0}")]
    UndefinedType(String),
}

/// The merged result of all api/*.toml files.
#[derive(Debug, Clone, Default)]
pub struct ApiModel {
    pub types: Vec<TypeDef>,
    pub functions: Vec<FunctionDesc>,
    pub managed_components: Vec<ManagedComponentDesc>,
}

impl ApiModel {
    /// Load all .toml files from the given directory and merge them.
    pub fn load_dir(api_dir: &Path) -> Result<Self, LoadError> {
        let mut model = ApiModel::default();

        let mut entries: Vec<_> = std::fs::read_dir(api_dir)
            .map_err(|e| LoadError::Io {
                path: api_dir.display().to_string(),
                source: e,
            })?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|ext| ext == "toml"))
            .collect();

        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            let path = entry.path();
            let content = std::fs::read_to_string(&path).map_err(|e| LoadError::Io {
                path: path.display().to_string(),
                source: e,
            })?;
            let file: ApiFile = toml::from_str(&content).map_err(|e| LoadError::Parse {
                path: path.display().to_string(),
                source: e,
            })?;
            model.merge(file);
        }

        model.validate()?;
        Ok(model)
    }

    /// Load from a single TOML string (useful for tests).
    pub fn load_str(content: &str) -> Result<Self, LoadError> {
        let file: ApiFile = toml::from_str(content).map_err(|e| LoadError::Parse {
            path: "<string>".to_owned(),
            source: e,
        })?;
        let mut model = ApiModel::default();
        model.merge(file);
        model.validate()?;
        Ok(model)
    }

    fn merge(&mut self, file: ApiFile) {
        let ns = file.namespace.unwrap_or_default();
        let ffi_group = file.ffi_group;
        self.types.extend(file.types.into_iter().map(|mut t| {
            if t.namespace.is_empty() {
                t.namespace = ns.clone();
            }
            t
        }));
        self.functions
            .extend(file.functions.into_iter().map(|mut f| {
                if f.namespace.is_empty() {
                    f.namespace = ns.clone();
                }
                if f.ffi_group.is_empty() {
                    f.ffi_group = ffi_group.clone();
                }
                f
            }));
        self.managed_components.extend(file.managed_components);
    }

    fn validate(&self) -> Result<(), LoadError> {
        // Check duplicate function names.
        let mut fn_names = HashSet::new();
        for func in &self.functions {
            if !fn_names.insert(&func.name) {
                return Err(LoadError::DuplicateFunction(func.name.clone()));
            }
        }

        // Check duplicate type names.
        let mut type_names = HashSet::new();
        for ty in &self.types {
            if !type_names.insert(&ty.name) {
                return Err(LoadError::DuplicateType(ty.name.clone()));
            }
        }

        let mut managed_component_ids = HashSet::new();
        let mut managed_component_names = HashSet::new();
        for component in &self.managed_components {
            if !managed_component_ids.insert(component.id) {
                return Err(LoadError::DuplicateManagedComponentId(component.id));
            }
            if !managed_component_names.insert(component.name.as_str()) {
                return Err(LoadError::DuplicateManagedComponentName(
                    component.name.clone(),
                ));
            }
        }

        // Build set of known types (including pointer types and void).
        let known_types: HashSet<&str> = self
            .types
            .iter()
            .map(|t| t.name.as_str())
            .chain(std::iter::once("void"))
            .collect();

        // Validate type references in functions.
        for func in &self.functions {
            let ret = strip_pointer(&func.returns);
            if !known_types.contains(ret) {
                return Err(LoadError::UndefinedType(func.returns.clone()));
            }
            for param in &func.params {
                let ty = strip_pointer(&param.ty);
                if !known_types.contains(ty) {
                    return Err(LoadError::UndefinedType(param.ty.clone()));
                }
            }
        }

        // Validate type references in struct fields.
        for ty in &self.types {
            for field in &ty.fields {
                let fty = strip_pointer(&field.ty);
                if !known_types.contains(fty) {
                    return Err(LoadError::UndefinedType(field.ty.clone()));
                }
            }
        }

        Ok(())
    }
}

/// Strip `*const ` or `*mut ` pointer prefixes to get the base type name.
/// Returns `None` for `AssetRef<*>` types (the inner type is an engine type,
/// not a TOML-defined type, so validation should skip it).
fn strip_pointer(ty: &str) -> &str {
    if crate::schema::parse_asset_ref(ty).is_some() {
        return "void";
    }
    let mut s = ty;
    loop {
        if let Some(rest) = s.strip_prefix("*const ") {
            s = rest;
        } else if let Some(rest) = s.strip_prefix("*mut ") {
            s = rest;
        } else if s.starts_with('[') {
            if let Some(semi) = s.find(';') {
                return s[1..semi].trim();
            }
            return s;
        } else {
            return s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn load_str_basic() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[functions]]
            name = "get_value"
            returns = "f32"
            params = []
        "#,
        )
        .unwrap();
        assert_eq!(model.types.len(), 1);
        assert_eq!(model.functions.len(), 1);
    }

    #[test]
    fn load_str_with_pointer_types() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "Vec3"
            kind = "struct"
            fields = [
                { name = "x", type = "f32" },
            ]

            [[functions]]
            name = "get_pos"
            returns = "f32"
            params = [
                { name = "out", type = "*mut Vec3" },
            ]
        "#,
        )
        .unwrap();
        assert_eq!(model.functions[0].params[0].ty, "*mut Vec3");
    }

    #[test]
    fn duplicate_function_error() {
        let result = ApiModel::load_str(
            r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[functions]]
            name = "foo"
            returns = "f32"
            params = []

            [[functions]]
            name = "foo"
            returns = "f32"
            params = []
        "#,
        );
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, LoadError::DuplicateFunction(name) if name == "foo"));
    }

    #[test]
    fn duplicate_type_error() {
        let result = ApiModel::load_str(
            r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[types]]
            name = "f32"
            kind = "primitive"
        "#,
        );
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), LoadError::DuplicateType(_)));
    }

    #[test]
    fn duplicate_managed_component_id_error() {
        let result = ApiModel::load_str(
            r#"
            [[managed_components]]
            id = 1
            name = "A"
            csharp_type = "A"
            rust_probe = "true"

            [[managed_components]]
            id = 1
            name = "B"
            csharp_type = "B"
            rust_probe = "true"
        "#,
        );
        assert!(matches!(
            result.unwrap_err(),
            LoadError::DuplicateManagedComponentId(1)
        ));
    }

    #[test]
    fn duplicate_managed_component_name_error() {
        let result = ApiModel::load_str(
            r#"
            [[managed_components]]
            id = 1
            name = "A"
            csharp_type = "A"
            rust_probe = "true"

            [[managed_components]]
            id = 2
            name = "A"
            csharp_type = "B"
            rust_probe = "true"
        "#,
        );
        assert!(matches!(
            result.unwrap_err(),
            LoadError::DuplicateManagedComponentName(name) if name == "A"
        ));
    }

    #[test]
    fn undefined_return_type_error() {
        let result = ApiModel::load_str(
            r#"
            [[functions]]
            name = "foo"
            returns = "NonExistent"
            params = []
        "#,
        );
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), LoadError::UndefinedType(t) if t == "NonExistent"));
    }

    #[test]
    fn undefined_param_type_error() {
        let result = ApiModel::load_str(
            r#"
            [[types]]
            name = "f32"
            kind = "primitive"

            [[functions]]
            name = "foo"
            returns = "f32"
            params = [
                { name = "x", type = "Missing" },
            ]
        "#,
        );
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), LoadError::UndefinedType(_)));
    }

    #[test]
    fn undefined_field_type_error() {
        let result = ApiModel::load_str(
            r#"
            [[types]]
            name = "Foo"
            kind = "struct"
            fields = [
                { name = "x", type = "Missing" },
            ]
        "#,
        );
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), LoadError::UndefinedType(_)));
    }

    #[test]
    fn void_return_is_valid() {
        let model = ApiModel::load_str(
            r#"
            [[functions]]
            name = "do_nothing"
            params = []
        "#,
        )
        .unwrap();
        assert_eq!(model.functions[0].returns, "void");
    }

    #[test]
    fn load_dir_reads_all_tomls() {
        let dir = std::env::temp_dir().join("acacia_bindgen_test_load_dir");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        fs::write(
            dir.join("types.toml"),
            r#"
            [[types]]
            name = "f32"
            kind = "primitive"
        "#,
        )
        .unwrap();

        fs::write(
            dir.join("funcs.toml"),
            r#"
            [[functions]]
            name = "get_val"
            returns = "f32"
            params = []
        "#,
        )
        .unwrap();

        let model = ApiModel::load_dir(&dir).unwrap();
        assert_eq!(model.types.len(), 1);
        assert_eq!(model.functions.len(), 1);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn load_actual_api_dir() {
        let api_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("api");
        let model = ApiModel::load_dir(&api_dir).unwrap();
        assert!(!model.types.is_empty());
        assert!(!model.functions.is_empty());
    }

    #[test]
    fn load_dir_ignores_non_toml() {
        let dir = std::env::temp_dir().join("acacia_bindgen_test_ignore");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        fs::write(dir.join("readme.md"), "not toml").unwrap();
        fs::write(
            dir.join("types.toml"),
            r#"
            [[types]]
            name = "f32"
            kind = "primitive"
        "#,
        )
        .unwrap();

        let model = ApiModel::load_dir(&dir).unwrap();
        assert_eq!(model.types.len(), 1);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn namespace_stamping_from_file() {
        let model = ApiModel::load_str(
            r#"
            namespace = "Acacia.Engine.Physics"

            [[types]]
            name = "f32"
            kind = "primitive"

            [[functions]]
            name = "do_physics"
            returns = "f32"
            params = []
        "#,
        )
        .unwrap();
        assert_eq!(model.types[0].namespace, "Acacia.Engine.Physics");
        assert_eq!(model.functions[0].namespace, "Acacia.Engine.Physics");
    }

    #[test]
    fn item_namespace_overrides_file() {
        let model = ApiModel::load_str(
            r#"
            namespace = "Acacia.Engine.Physics"

            [[types]]
            name = "f32"
            kind = "primitive"
            namespace = "Acacia.Engine"

            [[functions]]
            name = "do_physics"
            returns = "f32"
            params = []
        "#,
        )
        .unwrap();
        assert_eq!(model.types[0].namespace, "Acacia.Engine");
        assert_eq!(model.functions[0].namespace, "Acacia.Engine.Physics");
    }

    #[test]
    fn no_namespace_defaults_to_empty() {
        let model = ApiModel::load_str(
            r#"
            [[types]]
            name = "f32"
            kind = "primitive"
        "#,
        )
        .unwrap();
        assert_eq!(model.types[0].namespace, "");
    }

    #[test]
    fn ffi_group_stamps_functions_from_file() {
        let model = ApiModel::load_str(
            r#"
            ffi_group = "Transform"

            [[functions]]
            name = "acacia_entity_get_transform_3d"
            returns = "void"
        "#,
        )
        .unwrap();
        assert_eq!(model.functions[0].ffi_group, "Transform");
    }

    #[test]
    fn resolve_namespace_empty_to_default() {
        assert_eq!(resolve_namespace(""), DEFAULT_NAMESPACE);
        assert_eq!(
            resolve_namespace("Acacia.Engine.Physics"),
            "Acacia.Engine.Physics"
        );
    }

    #[test]
    fn subfolder_mapping() {
        assert_eq!(namespace_to_subfolder("Acacia.Engine"), "Engine");
        assert_eq!(namespace_to_subfolder(""), "Engine");
        assert_eq!(
            namespace_to_subfolder("Acacia.Engine.Physics"),
            "Engine/Physics"
        );
        assert_eq!(
            namespace_to_subfolder("Acacia.Engine.Rendering"),
            "Engine/Rendering"
        );
        assert_eq!(
            namespace_to_subfolder("Acacia.Engine.Audio"),
            "Engine/Audio"
        );
        assert_eq!(
            namespace_to_subfolder("Acacia.Engine.Input"),
            "Engine/Input"
        );
    }
}
