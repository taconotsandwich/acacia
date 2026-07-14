use serde::{Deserialize, Serialize};

/// Top-level structure of an api/*.toml file. All fields are optional since
/// each TOML file may only contain a subset of definition kinds.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApiFile {
    #[serde(default)]
    pub namespace: Option<String>,
    #[serde(default)]
    pub ffi_group: String,
    #[serde(default)]
    pub types: Vec<TypeDef>,
    #[serde(default)]
    pub functions: Vec<FunctionDesc>,
    #[serde(default)]
    pub managed_components: Vec<ManagedComponentDesc>,
}

/// A type definition (primitive, struct, or enum).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeDef {
    pub name: String,
    pub kind: TypeKind,
    #[serde(default)]
    pub fields: Vec<FieldDesc>,
    #[serde(default)]
    pub variants: Vec<String>,
    #[serde(default = "default_repr")]
    pub repr: String,
    #[serde(default)]
    pub generate_ffi: bool,
    #[serde(default)]
    pub layout_hash: bool,
    #[serde(default)]
    pub public: bool,
    #[serde(default)]
    pub doc: String,
    #[serde(default)]
    pub namespace: String,
    #[serde(default)]
    pub csharp_name: String,
    #[serde(default)]
    pub skip_csharp: bool,
}

pub(crate) fn default_repr() -> String {
    "i32".to_owned()
}

/// The kind of a type definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeKind {
    Primitive,
    Struct,
    Enum,
}

/// A field within a struct type or component.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldDesc {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
}

/// A function exposed via the C ABI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionDesc {
    pub name: String,
    #[serde(default)]
    pub params: Vec<ParamDesc>,
    #[serde(default = "default_void")]
    pub returns: String,
    #[serde(default)]
    pub doc: String,
    #[serde(default)]
    pub namespace: String,
    #[serde(default)]
    pub skip_csharp: bool,
    #[serde(default)]
    pub ffi_group: String,
    #[serde(default)]
    pub ffi_mode: FfiCallMode,
    #[serde(default)]
    pub package: String,
}

fn default_void() -> String {
    "void".to_owned()
}

/// Describes how the managed binding should treat a native function at the FFI
/// boundary. This is diagnostics and generation metadata; it does not create a
/// duplicate public C# API.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FfiCallMode {
    #[default]
    Direct,
    SnapshotRead,
    CommandWrite,
    Query,
    EventBuffer,
    AuthoringOnly,
}

/// A parameter of a function or callback.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamDesc {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default)]
    pub web_single_value: bool,
}

/// A native engine component exposed to C# as a managed wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManagedComponentDesc {
    pub id: u32,
    pub name: String,
    pub csharp_type: String,
    pub rust_probe: String,
    #[serde(default)]
    pub csharp_bases: Vec<String>,
}

/// If `ty` is `"AssetRef<Mesh>"`, returns `Some("Mesh")`. Otherwise `None`.
pub fn parse_asset_ref(ty: &str) -> Option<&str> {
    let inner = ty.strip_prefix("AssetRef<")?;
    let inner = inner.strip_suffix('>')?;
    if inner.is_empty() {
        None
    } else {
        Some(inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_type_def_primitive() {
        let toml_str = r#"
            [[types]]
            name = "f32"
            kind = "primitive"
        "#;
        let file: ApiFile = toml::from_str(toml_str).unwrap();
        assert_eq!(file.types.len(), 1);
        assert_eq!(file.types[0].name, "f32");
        assert_eq!(file.types[0].kind, TypeKind::Primitive);
    }

    #[test]
    fn parse_type_def_struct() {
        let toml_str = r#"
            [[types]]
            name = "Vec3"
            kind = "struct"
            fields = [
                { name = "x", type = "f32" },
                { name = "y", type = "f32" },
                { name = "z", type = "f32" },
            ]
        "#;
        let file: ApiFile = toml::from_str(toml_str).unwrap();
        assert_eq!(file.types[0].fields.len(), 3);
        assert_eq!(file.types[0].fields[0].name, "x");
        assert_eq!(file.types[0].fields[0].ty, "f32");
    }

    #[test]
    fn parse_type_def_enum() {
        let toml_str = r#"
            [[types]]
            name = "StatusCode"
            kind = "enum"
            variants = ["Ok", "EntityDead"]
        "#;
        let file: ApiFile = toml::from_str(toml_str).unwrap();
        assert_eq!(file.types[0].kind, TypeKind::Enum);
        assert_eq!(file.types[0].variants, vec!["Ok", "EntityDead"]);
    }

    #[test]
    fn parse_function() {
        let toml_str = r#"
            [[functions]]
            name = "acacia_entity_create"
            returns = "Entity"
            params = []
            doc = "Create a new entity."
        "#;
        let file: ApiFile = toml::from_str(toml_str).unwrap();
        assert_eq!(file.functions.len(), 1);
        assert_eq!(file.functions[0].name, "acacia_entity_create");
        assert_eq!(file.functions[0].returns, "Entity");
        assert_eq!(file.functions[0].ffi_mode, FfiCallMode::Direct);
    }

    #[test]
    fn parse_function_ffi_classification() {
        let toml_str = r#"
            [[functions]]
            name = "acacia_entity_get_transform_3d"
            returns = "StatusCode"
            ffi_group = "Transform"
            ffi_mode = "snapshot_read"
        "#;
        let file: ApiFile = toml::from_str(toml_str).unwrap();
        assert_eq!(file.functions[0].ffi_group, "Transform");
        assert_eq!(file.functions[0].ffi_mode, FfiCallMode::SnapshotRead);
    }

    #[test]
    fn parse_function_with_params() {
        let toml_str = r#"
            [[functions]]
            name = "acacia_entity_destroy"
            returns = "StatusCode"
            params = [
                { name = "entity", type = "Entity" },
            ]
        "#;
        let file: ApiFile = toml::from_str(toml_str).unwrap();
        assert_eq!(file.functions[0].params.len(), 1);
        assert_eq!(file.functions[0].params[0].name, "entity");
        assert_eq!(file.functions[0].params[0].ty, "Entity");
    }

    #[test]
    fn default_returns_is_void() {
        let toml_str = r#"
            [[functions]]
            name = "acacia_clear_error"
            params = []
        "#;
        let file: ApiFile = toml::from_str(toml_str).unwrap();
        assert_eq!(file.functions[0].returns, "void");
    }

    #[test]
    fn empty_file_parses() {
        let file: ApiFile = toml::from_str("").unwrap();
        assert!(file.types.is_empty());
        assert!(file.functions.is_empty());
    }

    #[test]
    fn round_trip_serialize() {
        let file = ApiFile {
            namespace: None,
            ffi_group: String::new(),
            types: vec![TypeDef {
                name: "Vec3".to_owned(),
                kind: TypeKind::Struct,
                fields: vec![FieldDesc {
                    name: "x".to_owned(),
                    ty: "f32".to_owned(),
                }],
                variants: vec![],
                repr: "i32".to_owned(),
                generate_ffi: false,
                layout_hash: false,
                public: false,
                doc: String::new(),
                namespace: String::new(),
                csharp_name: String::new(),
                skip_csharp: false,
            }],
            functions: vec![],
            managed_components: vec![],
        };
        let serialized = toml::to_string(&file).unwrap();
        let deserialized: ApiFile = toml::from_str(&serialized).unwrap();
        assert_eq!(deserialized.types.len(), 1);
        assert_eq!(deserialized.types[0].name, "Vec3");
    }

    #[test]
    fn parse_managed_component() {
        let toml_str = r#"
            [[managed_components]]
            id = 19
            name = "Rigidbody3D"
            csharp_type = "Rigidbody3D"
            rust_probe = "world.get_component::<acacia_physics3d::Rigidbody3D>(entity).is_some()"
        "#;
        let file: ApiFile = toml::from_str(toml_str).unwrap();
        assert_eq!(file.managed_components.len(), 1);
        assert_eq!(file.managed_components[0].id, 19);
        assert_eq!(file.managed_components[0].name, "Rigidbody3D");
    }

    #[test]
    fn parse_asset_ref_valid() {
        assert_eq!(parse_asset_ref("AssetRef<Mesh>"), Some("Mesh"));
        assert_eq!(parse_asset_ref("AssetRef<Material>"), Some("Material"));
    }

    #[test]
    fn parse_asset_ref_invalid() {
        assert_eq!(parse_asset_ref("f32"), None);
        assert_eq!(parse_asset_ref("AssetRef<>"), None);
        assert_eq!(parse_asset_ref("Vec3"), None);
    }
}
