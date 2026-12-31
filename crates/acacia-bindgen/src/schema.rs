use serde::{Deserialize, Serialize};

/// Which target environments include a modeled FFI entry point.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FfiTargets {
    #[default]
    All,
    Native,
    Browser,
    Server,
}

impl FfiTargets {
    /// Whether native (desktop/mobile/console) builds include this entry point.
    pub const fn includes_native(self) -> bool {
        !matches!(self, Self::Browser)
    }

    /// Whether browser (`ACACIA_BROWSER` / web bridge) builds include this entry point.
    pub const fn includes_browser(self) -> bool {
        matches!(self, Self::All | Self::Browser)
    }
}

/// Top-level structure of an api/*.toml file. All fields are optional since
/// each TOML file may only contain a subset of definition kinds.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApiFile {
    #[serde(default)]
    pub namespace: Option<String>,
    #[serde(default)]
    pub ffi_group: String,
    #[serde(default)]
    pub package: String,
    #[serde(default)]
    pub targets: Option<FfiTargets>,
    #[serde(default)]
    pub library: String,
    #[serde(default)]
    pub types: Vec<TypeDef>,
    #[serde(default)]
    pub functions: Vec<FunctionDesc>,
    #[serde(default)]
    pub managed_components: Vec<ManagedComponentDesc>,
    #[serde(default)]
    pub material_slots: Vec<MaterialSlot>,
    #[serde(default)]
    pub material_properties: Vec<MaterialProperties>,
}

/// A type definition (primitive, struct, enum, or callback).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeDef {
    pub name: String,
    pub kind: TypeKind,
    #[serde(default)]
    pub fields: Vec<FieldDesc>,
    /// Callback return type. Callback `fields` describe arguments in order.
    #[serde(default = "default_void")]
    pub returns: String,
    #[serde(default)]
    pub variants: Vec<String>,
    #[serde(default = "default_repr")]
    pub repr: String,
    #[serde(default)]
    pub generate_ffi: bool,
    /// External Rust crate that includes the generated definition. The engine
    /// reexports the identical type instead of defining a second ABI struct.
    #[serde(default)]
    pub rust_owner: String,
    /// Rust consumer module for the definition or external-owner reexport.
    #[serde(default)]
    pub rust_module: String,
    #[serde(default)]
    pub public: bool,
    #[serde(default)]
    pub doc: String,
    #[serde(default)]
    pub namespace: String,
    #[serde(default)]
    pub package: String,
    #[serde(default)]
    pub csharp_name: String,
    #[serde(default)]
    pub skip_csharp: bool,
    #[serde(default)]
    pub web_borrows: Vec<WebBorrow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebBorrow {
    pub pointer: String,
    /// Omit for an optional pointer to one value; otherwise names an element count.
    #[serde(default)]
    pub length: Option<String>,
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
    Callback,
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
    /// Release a buffer copied into the managed heap by the web bridge.
    #[serde(default)]
    pub web_release_buffer: bool,
    #[serde(default)]
    pub ffi_group: String,
    #[serde(default)]
    pub ffi_mode: FfiCallMode,
    #[serde(default)]
    pub package: String,
    #[serde(default)]
    pub targets: FfiTargets,
    #[serde(default)]
    pub library: String,
    #[serde(default)]
    pub entry_point: String,
    #[serde(default)]
    pub retain_wasm: bool,
}

impl FunctionDesc {
    /// Canonical exported C symbol name for this import (`entry_point` when
    /// aliasing a shared symbol such as `acacia_error_get_last`, otherwise `name`).
    pub fn symbol(&self) -> &str {
        if self.entry_point.is_empty() {
            &self.name
        } else {
            &self.entry_point
        }
    }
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
    /// Integer parameter holding the element count of a pointer it does not directly follow.
    #[serde(default)]
    pub web_length: Option<String>,
    /// Element count of a fixed-size array output that has no length parameter.
    #[serde(default)]
    pub web_fixed_elements: Option<usize>,
    /// Scalar parameter multiplying the inferred element count for strided buffers.
    #[serde(default)]
    pub web_length_multiplier: Option<String>,
    /// Constant elements per counted unit for packed scalar arrays (e.g. 2 for pairs, 3 for triples).
    #[serde(default)]
    pub web_elements_per_count: Option<usize>,
    /// Rust function that releases an owned byte-buffer output after copying.
    #[serde(default)]
    pub web_buffer_release: Option<String>,
}

/// A native engine component exposed to C# as a managed wrapper.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManagedComponentDesc {
    #[serde(default)]
    pub enableable: bool,
    pub id: u32,
    pub name: String,
    pub csharp_type: String,
    #[serde(default)]
    pub csharp_bases: Vec<String>,
}

/// If `ty` is `"AssetRef<Mesh>"`, returns `Some("Mesh")`. Otherwise `None`.
pub fn parse_asset_ref(ty: &str) -> Option<&str> {
    let inner = ty.strip_prefix("AssetRef<")?;
    let inner = inner.strip_suffix('>')?;
    if inner.is_empty() { None } else { Some(inner) }
}

/// The parameter and return types of a C function pointer type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnPointer<'a> {
    pub params: Vec<&'a str>,
    pub returns: &'a str,
}

/// If `ty` is `"fn(u64, i32) -> u8"`, returns its parameter types `["u64", "i32"]`
/// and its return type `"u8"`. Otherwise `None`.
pub fn parse_fn_pointer(ty: &str) -> Option<FnPointer<'_>> {
    let (params, returns) = ty.strip_prefix("fn(")?.split_once(") -> ")?;
    Some(FnPointer {
        params: params.split(',').map(str::trim).collect(),
        returns: returns.trim(),
    })
}

#[cfg(test)]
#[path = "tests/schema/mod.rs"]
mod tests;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialSlot {
    pub id: u8,
    pub name: String,
    #[serde(default)]
    pub group: bool,
    #[serde(default)]
    pub flag: String,
    #[serde(default)]
    pub active: String,
    #[serde(default)]
    pub read_only: bool,
    pub fields: Vec<MaterialSlotField>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialSlotField {
    pub name: String,
    pub native: String,
    pub kind: MaterialSlotKind,
    #[serde(default)]
    pub asset: String,
    #[serde(default)]
    pub default: f32,
    #[serde(default)]
    pub activates: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MaterialSlotKind {
    Float,
    Color,
    Texture,
    Asset,
    Bool,
    Path,
    Model,
    Uint,
    Samplers,
}

/// One `[[material_properties]]` entry: the overridable properties of the
/// built-in material kind `material` (such as `Pbr`, whose Rust type is
/// `PbrMaterial`), in layout order.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialProperties {
    pub material: String,
    pub properties: Vec<MaterialProperty>,
}

/// One property of a built-in material kind, named by its key.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct MaterialProperty {
    pub name: String,
    pub kind: MaterialPropertyKind,
    /// The texture slot a `texture` property fills, in the kind's slot
    /// order; the other kinds have none.
    #[serde(default)]
    pub slot: Option<u8>,
}

/// A property's value kind, spelled as the engine's `MaterialPropertyKind`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MaterialPropertyKind {
    Float,
    Vec2,
    Vec3,
    Color,
    Texture,
}
