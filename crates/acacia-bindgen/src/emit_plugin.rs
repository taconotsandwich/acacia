//! Optional bindings for a native plugin, generated from its own API file.
//!
//! A plugin can always be called with a hand-written `[LibraryImport]`. This writes
//! the same thing for you, so the C declarations, the C# imports and the Rust calls
//! come from one description and can't disagree with each other.
//!
//! An API file uses the engine's descriptor format, plus the plugin's declared name:
//!
//! ```toml
//! plugin = "my_physics"
//! namespace = "MyGame.Physics"
//!
//! [[functions]]
//! name = "step"
//! returns = "i32"
//! params = [{ name = "dt", type = "f32" }]
//! ```

use std::fmt::Write as _;

use serde::Deserialize;

use crate::schema::{ApiFile, FunctionDesc, TypeDef, TypeKind};

mod names;
mod rust;

use names::{C_KEYWORDS, RUST_UNESCAPABLE, csharp_ident};

const DEFAULT_NAMESPACE: &str = "AcaciaPlugins";

/// The generated files, with the names they're written under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginBindings {
    pub c_header: (String, String),
    pub csharp: (String, String),
    pub rust: (String, String),
    /// The plugin's own export table, for a plugin written in Rust.
    pub rust_exports: (String, String),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PluginBindingsError {
    #[error("cannot parse the plugin API file: {0}")]
    Parse(String),
    #[error("the plugin API file has no `plugin` name")]
    MissingPluginName,
    #[error("`{0}` is not a C identifier")]
    InvalidIdentifier(String),
    #[error(
        "{context} uses `{ty}`, which is not a primitive, a pointer, or a type this file defines"
    )]
    UnsupportedType { context: String, ty: String },
    #[error("{0} is a bool in a struct, which has no fixed C# layout; use u8")]
    BoolStructField(String),
}

#[derive(Deserialize)]
struct PluginName {
    #[serde(default)]
    plugin: String,
}

/// A type as the API file writes it.
#[derive(Clone, Copy)]
enum Ty<'a> {
    Void,
    Primitive(&'a str),
    Named(&'a str),
    Pointer { mutable: bool, to: &'a str },
}

impl<'a> Ty<'a> {
    fn parse(ty: &'a str, types: &[TypeDef], context: &str) -> Result<Self, PluginBindingsError> {
        if let Some(to) = ty.strip_prefix("*const ") {
            Self::parse(to, types, context)?;
            return Ok(Self::Pointer { mutable: false, to });
        }
        if let Some(to) = ty.strip_prefix("*mut ") {
            Self::parse(to, types, context)?;
            return Ok(Self::Pointer { mutable: true, to });
        }
        if ty == "void" {
            return Ok(Self::Void);
        }
        if primitive(ty).is_some() {
            return Ok(Self::Primitive(ty));
        }
        if types.iter().any(|defined| defined.name == ty) {
            return Ok(Self::Named(ty));
        }
        Err(PluginBindingsError::UnsupportedType {
            context: context.to_owned(),
            ty: ty.to_owned(),
        })
    }
}

/// A primitive's `(C, C#)` spellings. Its Rust spelling is its schema name.
fn primitive(ty: &str) -> Option<(&'static str, &'static str)> {
    Some(match ty {
        "bool" => ("bool", "bool"),
        "i8" => ("int8_t", "sbyte"),
        "i16" => ("int16_t", "short"),
        "i32" => ("int32_t", "int"),
        "i64" => ("int64_t", "long"),
        "u8" => ("uint8_t", "byte"),
        "u16" => ("uint16_t", "ushort"),
        "u32" => ("uint32_t", "uint"),
        "u64" => ("uint64_t", "ulong"),
        "f32" => ("float", "float"),
        "f64" => ("double", "double"),
        "usize" => ("size_t", "nuint"),
        "isize" => ("ptrdiff_t", "nint"),
        _ => return None,
    })
}

fn pascal_case(name: &str) -> String {
    name.split(['_', '-'])
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect()
}

fn snake_case(name: &str) -> String {
    let mut snake = String::with_capacity(name.len() + 4);
    for (index, letter) in name.chars().enumerate() {
        if letter.is_uppercase() && index != 0 {
            snake.push('_');
        }
        snake.extend(letter.to_lowercase());
    }
    snake
}

fn require_identifier(name: &str) -> Result<(), PluginBindingsError> {
    let mut letters = name.chars();
    let valid = letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
        && !C_KEYWORDS.contains(&name)
        && !RUST_UNESCAPABLE.contains(&name);
    if valid {
        Ok(())
    } else {
        Err(PluginBindingsError::InvalidIdentifier(name.to_owned()))
    }
}

struct Plugin<'a> {
    name: &'a str,
    import_key: &'a str,
    namespace: &'a str,
    types: &'a [TypeDef],
    functions: &'a [FunctionDesc],
}

impl Plugin<'_> {
    fn c_type_name(&self, name: &str) -> String {
        format!("{}_{}", self.name, snake_case(name))
    }

    fn c_type(&self, ty: Ty<'_>) -> String {
        match ty {
            Ty::Void => "void".to_owned(),
            Ty::Primitive(name) => primitive(name).expect("a parsed primitive").0.to_owned(),
            Ty::Named(name) => self.c_type_name(name),
            Ty::Pointer { mutable, to } => {
                let to = Ty::parse(to, self.types, "").expect("a parsed pointee");
                let qualifier = if mutable { "" } else { "const " };
                format!("{qualifier}{}*", self.c_type(to))
            }
        }
    }

    fn csharp_type(&self, ty: Ty<'_>) -> String {
        match ty {
            Ty::Void => "void".to_owned(),
            Ty::Primitive(name) => primitive(name).expect("a parsed primitive").1.to_owned(),
            Ty::Named(name) => name.to_owned(),
            Ty::Pointer { to, .. } => {
                let to = Ty::parse(to, self.types, "").expect("a parsed pointee");
                format!("{}*", self.csharp_type(to))
            }
        }
    }

    fn validate(&self) -> Result<(), PluginBindingsError> {
        require_identifier(self.name)?;
        for ty in self.types {
            require_identifier(&ty.name)?;
            match ty.kind {
                TypeKind::Enum => {
                    if !matches!(
                        ty.repr.as_str(),
                        "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64"
                    ) {
                        return Err(PluginBindingsError::UnsupportedType {
                            context: format!("enum {}", ty.name),
                            ty: ty.repr.clone(),
                        });
                    }
                    for variant in &ty.variants {
                        require_identifier(variant)?;
                    }
                }
                TypeKind::Struct => {
                    for field in &ty.fields {
                        require_identifier(&field.name)?;
                        let context = format!("{}.{}", ty.name, field.name);
                        Ty::parse(&field.ty, self.types, &context)?;
                        if field.ty == "bool" {
                            return Err(PluginBindingsError::BoolStructField(context));
                        }
                    }
                }
                TypeKind::Primitive | TypeKind::Callback => {
                    return Err(PluginBindingsError::UnsupportedType {
                        context: "a plugin API file".to_owned(),
                        ty: ty.name.clone(),
                    });
                }
            }
        }
        for function in self.functions {
            require_identifier(&function.name)?;
            Ty::parse(&function.returns, self.types, &function.name)?;
            for param in &function.params {
                require_identifier(&param.name)?;
                let context = format!("{}({})", function.name, param.name);
                Ty::parse(&param.ty, self.types, &context)?;
            }
        }
        Ok(())
    }

    fn function_types<'f>(
        &'f self,
        function: &'f FunctionDesc,
    ) -> (Ty<'f>, Vec<(&'f str, Ty<'f>)>) {
        let returns = Ty::parse(&function.returns, self.types, "").expect("a validated type");
        let params = function
            .params
            .iter()
            .map(|param| {
                let ty = Ty::parse(&param.ty, self.types, "").expect("a validated type");
                (param.name.as_str(), ty)
            })
            .collect();
        (returns, params)
    }

    /// How the plugin's description signs `function`, which every binding checks
    /// before it calls, such as `bool(u32,*mut {f32,u8,*const u8})`. It spells
    /// types as the C ABI sees them, so changing a layout changes the signature:
    /// an enum is its repr, and a struct its fields in braces.
    fn signature(&self, function: &FunctionDesc) -> String {
        let (returns, params) = self.function_types(function);
        let params = params
            .iter()
            .map(|(_, ty)| self.abi_type(*ty, &mut Vec::new()))
            .collect::<Vec<_>>()
            .join(",");
        format!("{}({params})", self.abi_type(returns, &mut Vec::new()))
    }

    /// `ty` as [`signature`](Self::signature) spells it. `open` holds the structs
    /// being spelled out, so a struct that points to itself names itself there
    /// instead of recursing.
    fn abi_type(&self, ty: Ty<'_>, open: &mut Vec<String>) -> String {
        match ty {
            Ty::Void => "void".to_owned(),
            Ty::Primitive(name) => name.to_owned(),
            Ty::Pointer { mutable, to } => {
                let to = Ty::parse(to, self.types, "").expect("a parsed pointee");
                let qualifier = if mutable { "mut" } else { "const" };
                format!("*{qualifier} {}", self.abi_type(to, open))
            }
            Ty::Named(name) => {
                let defined = self
                    .types
                    .iter()
                    .find(|defined| defined.name == name)
                    .expect("a parsed type");
                match defined.kind {
                    TypeKind::Enum => defined.repr.clone(),
                    TypeKind::Struct if open.iter().any(|open| open == name) => name.to_owned(),
                    TypeKind::Struct => {
                        open.push(name.to_owned());
                        let fields = defined
                            .fields
                            .iter()
                            .map(|field| {
                                let ty = Ty::parse(&field.ty, self.types, "").expect("validated");
                                self.abi_type(ty, open)
                            })
                            .collect::<Vec<_>>()
                            .join(",");
                        open.pop();
                        format!("{{{fields}}}")
                    }
                    TypeKind::Primitive | TypeKind::Callback => {
                        unreachable!("rejected by validation")
                    }
                }
            }
        }
    }

    /// The name of this API's export table in C and Rust.
    fn exports_table(&self) -> String {
        format!("{}_EXPORTS", self.name.to_uppercase())
    }

    fn emit_c_header(&self) -> String {
        let guard = format!("{}_API_H", self.name.to_uppercase());
        let mut out = format!(
            "/* Generated by acacia-bindgen from {name}'s API file. Do not edit. */\n\n\
             #ifndef {guard}\n#define {guard}\n\n\
             #include <stdbool.h>\n#include <stddef.h>\n#include <stdint.h>\n\n\
             #include \"acacia_plugin.h\"\n\n",
            name = self.name,
        );
        for ty in self.types {
            let name = self.c_type_name(&ty.name);
            match ty.kind {
                TypeKind::Enum => {
                    let repr = primitive(&ty.repr).expect("a validated repr").0;
                    writeln!(out, "typedef {repr} {name};").unwrap();
                    let prefix = name.to_uppercase();
                    for (value, variant) in ty.variants.iter().enumerate() {
                        let variant = snake_case(variant).to_uppercase();
                        writeln!(out, "#define {prefix}_{variant} {value}").unwrap();
                    }
                }
                TypeKind::Struct => {
                    writeln!(out, "typedef struct {name} {{").unwrap();
                    for field in &ty.fields {
                        let field_ty = Ty::parse(&field.ty, self.types, "").expect("validated");
                        writeln!(out, "    {} {};", self.c_type(field_ty), field.name).unwrap();
                    }
                    writeln!(out, "}} {name};").unwrap();
                }
                TypeKind::Primitive | TypeKind::Callback => unreachable!("rejected by validation"),
            }
            out.push('\n');
        }
        for function in self.functions {
            let (returns, params) = self.function_types(function);
            let params = if params.is_empty() {
                "void".to_owned()
            } else {
                params
                    .iter()
                    .map(|(name, ty)| format!("{} {name}", self.c_type(*ty)))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            if !function.doc.is_empty() {
                writeln!(out, "/* {} */", function.doc).unwrap();
            }
            writeln!(
                out,
                "ACACIA_PLUGIN_API {} {}({params});",
                self.c_type(returns),
                function.name
            )
            .unwrap();
        }
        writeln!(
            out,
            "\n/* This API's entries for the plugin's acacia_plugin_export table. */"
        )
        .unwrap();
        write!(out, "#define {}", self.exports_table()).unwrap();
        for function in self.functions {
            write!(
                out,
                " \\\n    {{\"{name}\", (acacia_plugin_fn){name}, \"{signature}\"}},",
                name = function.name,
                signature = self.signature(function),
            )
            .unwrap();
        }
        write!(out, "\n\n#endif\n").unwrap();
        out
    }

    fn emit_csharp(&self) -> String {
        let class = format!("{}Bindings", pascal_case(self.name));
        let mut out = format!(
            "// Generated by acacia-bindgen from {name}'s API file. Do not edit.\n\n\
             using System.Runtime.CompilerServices;\n\
             using System.Runtime.InteropServices;\n\n\
             namespace {namespace};\n\n",
            name = self.name,
            namespace = self.namespace,
        );
        for ty in self.types {
            match ty.kind {
                TypeKind::Enum => {
                    let repr = primitive(&ty.repr).expect("a validated repr").1;
                    writeln!(out, "public enum {} : {repr}\n{{", ty.name).unwrap();
                    for variant in &ty.variants {
                        writeln!(out, "    {variant},").unwrap();
                    }
                    writeln!(out, "}}\n").unwrap();
                }
                TypeKind::Struct => {
                    writeln!(
                        out,
                        "[StructLayout(LayoutKind.Sequential)]\npublic unsafe struct {}\n{{",
                        ty.name
                    )
                    .unwrap();
                    for field in &ty.fields {
                        let field_ty = Ty::parse(&field.ty, self.types, "").expect("validated");
                        writeln!(
                            out,
                            "    public {} {};",
                            self.csharp_type(field_ty),
                            csharp_ident(&field.name)
                        )
                        .unwrap();
                    }
                    writeln!(out, "}}\n").unwrap();
                }
                TypeKind::Primitive | TypeKind::Callback => unreachable!("rejected by validation"),
            }
        }
        writeln!(out, "public static unsafe partial class {class}\n{{").unwrap();
        writeln!(
            out,
            "    private const string Library = \"{}\";",
            self.import_key
        )
        .unwrap();
        // The engine refuses to bind these imports unless the plugin exports each
        // function with this file's signature for it.
        write!(
            out,
            "\n    [ModuleInitializer]\n    \
             internal static void RequireSignatures() =>\n        \
             global::Acacia.Engine.NativePluginSignatures.Require(\n            \
             typeof({class}).Assembly,\n            \
             Library,\n            \
             \"{name}\"",
            name = self.name,
        )
        .unwrap();
        for function in self.functions {
            write!(
                out,
                ",\n            (\"{}\", \"{}\")",
                function.name,
                self.signature(function)
            )
            .unwrap();
        }
        out.push_str(");\n");
        for function in self.functions {
            let (returns, params) = self.function_types(function);
            let params = params
                .iter()
                .map(|(name, ty)| {
                    let marshal = if matches!(ty, Ty::Primitive("bool")) {
                        "[MarshalAs(UnmanagedType.U1)] "
                    } else {
                        ""
                    };
                    format!("{marshal}{} {}", self.csharp_type(*ty), csharp_ident(name))
                })
                .collect::<Vec<_>>()
                .join(", ");
            out.push('\n');
            if !function.doc.is_empty() {
                writeln!(out, "    /// <summary>{}</summary>", function.doc).unwrap();
            }
            writeln!(out, "    [LibraryImport(Library)]").unwrap();
            writeln!(
                out,
                "    [UnmanagedCallConv(CallConvs = new[] {{ typeof(CallConvCdecl) }})]"
            )
            .unwrap();
            if matches!(returns, Ty::Primitive("bool")) {
                writeln!(out, "    [return: MarshalAs(UnmanagedType.U1)]").unwrap();
            }
            writeln!(
                out,
                "    public static partial {} {}({params});",
                self.csharp_type(returns),
                csharp_ident(&function.name)
            )
            .unwrap();
        }
        out.push_str("}\n");
        out
    }
}

/// Generate a plugin's bindings from the text of its API file. `import_key` is the
/// plugin's key in the project's `acacia.toml`, which C# imports it by; it defaults
/// to the plugin's name.
pub fn emit(source: &str, import_key: Option<&str>) -> Result<PluginBindings, PluginBindingsError> {
    let parse_error = |error: toml::de::Error| PluginBindingsError::Parse(error.to_string());
    let PluginName { plugin: name } = toml::from_str(source).map_err(parse_error)?;
    let file: ApiFile = toml::from_str(source).map_err(parse_error)?;
    if name.is_empty() {
        return Err(PluginBindingsError::MissingPluginName);
    }
    let plugin = Plugin {
        name: &name,
        import_key: import_key.unwrap_or(&name),
        namespace: file.namespace.as_deref().unwrap_or(DEFAULT_NAMESPACE),
        types: &file.types,
        functions: &file.functions,
    };
    plugin.validate()?;
    Ok(PluginBindings {
        c_header: (format!("{name}_api.h"), plugin.emit_c_header()),
        csharp: (
            format!("{}Bindings.g.cs", pascal_case(&name)),
            plugin.emit_csharp(),
        ),
        rust: (format!("{name}_bindings.rs"), plugin.emit_rust()),
        rust_exports: (format!("{name}_exports.rs"), plugin.emit_rust_exports()),
    })
}

#[cfg(test)]
#[path = "tests/emit_plugin/mod.rs"]
mod tests;
