use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::schema::*;
mod rust_owner;

#[cfg(test)]
#[path = "tests/loader/mod.rs"]
mod tests;

pub const DEFAULT_NAMESPACE: &str = "Acacia.Engine";

/// Return the effective namespace for an item, falling back to the default.
pub fn resolve_namespace(ns: &str) -> &str {
    if ns.is_empty() { DEFAULT_NAMESPACE } else { ns }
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
    IO { path: String, source: std::io::Error },
    #[error("failed to parse {path}: {source}")]
    Parse { path: String, source: toml::de::Error },
    #[error("duplicate descriptor {stem}.toml: registered by {first} and {second}")]
    DuplicateDescriptor {
        stem: String,
        first: String,
        second: String,
    },
    #[error("duplicate function name: {name} (defined in {first} and {second})")]
    DuplicateFunction {
        name: String,
        first: String,
        second: String,
    },
    #[error("duplicate type name: {name} (defined in {first} and {second})")]
    DuplicateType {
        name: String,
        first: String,
        second: String,
    },
    #[error("duplicate managed component id: {id} (declared in {first} and {second})")]
    DuplicateManagedComponentId { id: u32, first: String, second: String },
    #[error("duplicate managed component name: {name} (declared in {first} and {second})")]
    DuplicateManagedComponentName {
        name: String,
        first: String,
        second: String,
    },
    #[error(
        "managed components {enableable} and {not_enableable} share the C# base {base}, \
         which carries the enable flag, but only {enableable} is enableable"
    )]
    ManagedComponentBaseEnablement {
        base: String,
        enableable: String,
        not_enableable: String,
    },
    #[error("duplicate material properties for {material} (declared in {first} and {second})")]
    DuplicateMaterialProperties {
        material: String,
        first: String,
        second: String,
    },
    #[error("duplicate property {name} of material {material}")]
    DuplicateMaterialProperty { material: String, name: String },
    #[error("property {name} of material {material} fills texture slot {slot}, which another property fills")]
    DuplicateMaterialTextureSlot { material: String, name: String, slot: u8 },
    #[error("property {name} of material {material} is a texture with no slot, or a value with one")]
    MaterialTextureSlotMismatch { material: String, name: String },
    #[error("undefined type reference: {0}")]
    UndefinedType(String),
    #[error(
        "{function}.{parameter} has function pointer type {ty}; \
         its parameters and return must be primitive types"
    )]
    InvalidFnPointer {
        function: String,
        parameter: String,
        ty: String,
    },
    #[error("invalid Rust type owner for {ty}: {reason}")]
    InvalidRustOwner { ty: String, reason: String },
    #[error("invalid web length multiplier {multiplier} for {function}.{parameter}")]
    InvalidWebLengthMultiplier {
        function: String,
        parameter: String,
        multiplier: String,
    },
    #[error("invalid web length {length} for {function}.{parameter}")]
    InvalidWebLength {
        function: String,
        parameter: String,
        length: String,
    },
    #[error("invalid web fixed element count {elements} for {function}.{parameter}")]
    InvalidWebFixedElements {
        function: String,
        parameter: String,
        elements: usize,
    },
    #[error("invalid web elements per count {elements} for {function}.{parameter}")]
    InvalidWebElementsPerCount {
        function: String,
        parameter: String,
        elements: usize,
    },
    #[error(
        "{function}.{parameter} does not say whether {length} is its length: \
         declare web_length, web_single_value or web_fixed_elements"
    )]
    UndeclaredWebPointerLength {
        function: String,
        parameter: String,
        length: String,
    },
    #[error("invalid web borrow {pointer}/{length:?} in {ty}")]
    InvalidWebBorrow {
        ty: String,
        pointer: String,
        length: Option<String>,
    },
    #[error("function {function} specifies unknown native library `{library}`")]
    InvalidLibrary { function: String, library: String },
    #[error(
        "{function}.{parameter} returns a host address and cannot cross browser targets; \
         set targets = \"native\" or \"server\""
    )]
    HostAddressOnBrowserTarget { function: String, parameter: String },
}

/// The merged result of every API descriptor, from every registered source.
#[derive(Debug, Clone, Default)]
pub struct ApiModel {
    pub types: Vec<TypeDef>,
    pub functions: Vec<FunctionDesc>,
    pub managed_components: Vec<ManagedComponentDesc>,
    pub material_slots: Vec<MaterialSlot>,
    pub material_properties: Vec<MaterialProperties>,
}

impl ApiModel {
    /// Load every source in `api_sources::API_SOURCE_DIRS`, resolved against the
    /// workspace root. This is the load every generated artifact comes from.
    pub fn load_workspace(workspace_root: &Path) -> Result<Self, LoadError> {
        Self::load_sources(&crate::api_sources::registered_source_dirs(workspace_root))
    }

    /// Load an explicit list of source directories.
    ///
    /// The descriptors are composed by stem, so the merge order -- and every
    /// generated byte -- is independent of which directory holds which file and
    /// of the order the directories are listed in.
    pub fn load_sources(dirs: &[PathBuf]) -> Result<Self, LoadError> {
        let descriptors = crate::api_sources::compose(dirs)?;
        let mut files = Vec::with_capacity(descriptors.len());
        for descriptor in descriptors {
            let origin = descriptor.path.display().to_string();
            let content = std::fs::read_to_string(&descriptor.path).map_err(|e| LoadError::IO {
                path: origin.clone(),
                source: e,
            })?;
            let file: ApiFile = toml::from_str(&content).map_err(|e| LoadError::Parse {
                path: origin.clone(),
                source: e,
            })?;
            files.push((origin, file));
        }
        Self::from_files(files)
    }

    /// Load all .toml files from a single directory.
    pub fn load_dir(api_dir: &Path) -> Result<Self, LoadError> {
        Self::load_sources(&[api_dir.to_path_buf()])
    }

    /// Load from a single TOML string (useful for tests).
    pub fn load_str(content: &str) -> Result<Self, LoadError> {
        let file: ApiFile = toml::from_str(content).map_err(|e| LoadError::Parse {
            path: "<string>".to_owned(),
            source: e,
        })?;
        Self::from_files(vec![("<string>".to_owned(), file)])
    }

    /// Merge already-parsed descriptors, in the order given, into one model.
    fn from_files(files: Vec<(String, ApiFile)>) -> Result<Self, LoadError> {
        let mut model = ApiModel::default();
        let mut origins = SymbolOrigins::default();
        for (origin, file) in files {
            origins.claim(&origin, &file)?;
            model.merge(file);
        }
        model.validate_type_references()?;
        model.validate_managed_component_enablement()?;
        model.validate_material_properties()?;
        rust_owner::validate(&model)?;
        Ok(model)
    }

    fn merge(&mut self, file: ApiFile) {
        let ns = file.namespace.unwrap_or_default();
        let ffi_group = file.ffi_group;
        let default_package = file.package;
        let default_targets = file.targets;
        let default_library = file.library;
        self.types.extend(file.types.into_iter().map(|mut t| {
            if t.namespace.is_empty() {
                t.namespace = ns.clone();
            }
            if t.package.is_empty() {
                t.package = default_package.clone();
            }
            t
        }));
        self.functions.extend(file.functions.into_iter().map(|mut f| {
            if f.namespace.is_empty() {
                f.namespace = ns.clone();
            }
            if f.ffi_group.is_empty() {
                f.ffi_group = ffi_group.clone();
            }
            if f.package.is_empty() {
                f.package = default_package.clone();
            }
            if f.targets == FfiTargets::All
                && let Some(targets) = default_targets
            {
                f.targets = targets;
            }
            if f.library.is_empty() {
                f.library = default_library.clone();
            }
            f
        }));
        self.managed_components.extend(file.managed_components);
        self.material_slots.extend(file.material_slots);
        self.material_properties.extend(file.material_properties);
    }

    /// Each property is one key of its material, so a name appears once, and
    /// each texture property fills a slot of its own.
    fn validate_material_properties(&self) -> Result<(), LoadError> {
        for entry in &self.material_properties {
            let mut names = HashSet::new();
            let mut slots = HashSet::new();
            for property in &entry.properties {
                if !names.insert(property.name.as_str()) {
                    return Err(LoadError::DuplicateMaterialProperty {
                        material: entry.material.clone(),
                        name: property.name.clone(),
                    });
                }
                let texture = property.kind == crate::MaterialPropertyKind::Texture;
                if texture != property.slot.is_some() {
                    return Err(LoadError::MaterialTextureSlotMismatch {
                        material: entry.material.clone(),
                        name: property.name.clone(),
                    });
                }
                if let Some(slot) = property.slot
                    && !slots.insert(slot)
                {
                    return Err(LoadError::DuplicateMaterialTextureSlot {
                        material: entry.material.clone(),
                        name: property.name.clone(),
                        slot,
                    });
                }
            }
        }
        Ok(())
    }

    /// C# puts a managed component's `Enabled` property on its first base when
    /// it has one, so every component sharing that base has to agree on it.
    fn validate_managed_component_enablement(&self) -> Result<(), LoadError> {
        let mut bases: HashMap<&str, &ManagedComponentDesc> = HashMap::new();
        for component in &self.managed_components {
            let Some(base) = component.csharp_bases.first() else {
                continue;
            };
            let first = *bases.entry(base.as_str()).or_insert(component);
            if first.enableable != component.enableable {
                let (enableable, not_enableable) = if first.enableable {
                    (first, component)
                } else {
                    (component, first)
                };
                return Err(LoadError::ManagedComponentBaseEnablement {
                    base: base.clone(),
                    enableable: enableable.name.clone(),
                    not_enableable: not_enableable.name.clone(),
                });
            }
        }
        Ok(())
    }

    fn validate_type_references(&self) -> Result<(), LoadError> {
        // Build set of known types (including pointer types and void).
        let known_types: HashSet<&str> = self
            .types
            .iter()
            .map(|t| t.name.as_str())
            .chain(std::iter::once("void"))
            .collect();

        // Validate type references in functions.
        for func in &self.functions {
            if !matches!(
                func.library.as_str(),
                "" | "bindgen"
                    | "acacia_ffi"
                    | "acacia_net"
                    | "acacia_net_world"
                    | "acacia_http_server"
                    | "acacia_web_bridge"
            ) {
                return Err(LoadError::InvalidLibrary {
                    function: func.name.clone(),
                    library: func.library.clone(),
                });
            }
            let ret = strip_pointer(&func.returns);
            if !known_types.contains(ret) {
                return Err(LoadError::UndefinedType(func.returns.clone()));
            }
            for (index, param) in func.params.iter().enumerate() {
                if func.targets.includes_browser()
                    && (param.name == "out_address" || param.name.ends_with("_address"))
                    && matches!(param.ty.as_str(), "*mut u64" | "*mut usize")
                {
                    return Err(LoadError::HostAddressOnBrowserTarget {
                        function: func.name.clone(),
                        parameter: param.name.clone(),
                    });
                }
                if let Some(callback) = parse_fn_pointer(&param.ty) {
                    let primitive = |ty: &str| {
                        self.types
                            .iter()
                            .any(|def| def.name == ty && def.kind == TypeKind::Primitive)
                    };
                    if !callback.params.iter().all(|ty| primitive(ty)) || !primitive(callback.returns) {
                        return Err(LoadError::InvalidFnPointer {
                            function: func.name.clone(),
                            parameter: param.name.clone(),
                            ty: param.ty.clone(),
                        });
                    }
                } else if !known_types.contains(strip_pointer(&param.ty)) {
                    return Err(LoadError::UndefinedType(param.ty.clone()));
                }
                let is_pointer = param.ty.starts_with("*const ") || param.ty.starts_with("*mut ");
                if let Some(length) = &param.web_length {
                    let valid = is_pointer
                        && !param.web_single_value
                        && param.web_fixed_elements.is_none()
                        && param.web_buffer_release.is_none()
                        && func.params.iter().any(|candidate| {
                            candidate.name == *length
                                && matches!(candidate.ty.as_str(), "i16" | "i32" | "u32" | "usize" | "u16" | "u8")
                        });
                    if !valid {
                        return Err(LoadError::InvalidWebLength {
                            function: func.name.clone(),
                            parameter: param.name.clone(),
                            length: length.clone(),
                        });
                    }
                }
                if let Some(elements) = param.web_fixed_elements {
                    let valid = is_pointer
                        && elements > 0
                        && !param.web_single_value
                        && param.web_length_multiplier.is_none()
                        && param.web_elements_per_count.is_none()
                        && param.web_buffer_release.is_none();
                    if !valid {
                        return Err(LoadError::InvalidWebFixedElements {
                            function: func.name.clone(),
                            parameter: param.name.clone(),
                            elements,
                        });
                    }
                }
                if let Some(elements) = param.web_elements_per_count {
                    let valid = is_pointer
                        && elements > 1
                        && !param.web_single_value
                        && param.web_length_multiplier.is_none()
                        && param.web_fixed_elements.is_none()
                        && param.web_buffer_release.is_none()
                        && crate::emit_web_bridge::lowering::length_param_index(func, index).is_some();
                    if !valid {
                        return Err(LoadError::InvalidWebElementsPerCount {
                            function: func.name.clone(),
                            parameter: param.name.clone(),
                            elements,
                        });
                    }
                }
                if func.targets.includes_browser()
                    && let Some(length) = crate::emit_web_bridge::lowering::undeclared_web_length(func, index)
                {
                    return Err(LoadError::UndeclaredWebPointerLength {
                        function: func.name.clone(),
                        parameter: param.name.clone(),
                        length: length.to_owned(),
                    });
                }
                if let Some(multiplier) = &param.web_length_multiplier {
                    let valid = (param.ty.starts_with("*const ") || param.ty.starts_with("*mut "))
                        && !param.web_single_value
                        && param.web_elements_per_count.is_none()
                        && func.params.iter().any(|candidate| {
                            candidate.name == *multiplier
                                && matches!(candidate.ty.as_str(), "i16" | "i32" | "u32" | "usize" | "u16" | "u8")
                        });
                    if !valid {
                        return Err(LoadError::InvalidWebLengthMultiplier {
                            function: func.name.clone(),
                            parameter: param.name.clone(),
                            multiplier: multiplier.clone(),
                        });
                    }
                }
            }
        }

        // Validate type references in struct fields.
        for ty in &self.types {
            if ty.kind == TypeKind::Callback && !known_types.contains(strip_pointer(&ty.returns)) {
                return Err(LoadError::UndefinedType(ty.returns.clone()));
            }
            for slice in &ty.web_borrows {
                if ty.kind != TypeKind::Struct
                    || !ty.fields.iter().any(|field| {
                        field.name == slice.pointer
                            && field
                                .ty
                                .strip_prefix("*const ")
                                .is_some_and(|base| base != "void" && known_types.contains(base))
                    })
                    || slice.length.as_ref().is_some_and(|length| {
                        !ty.fields
                            .iter()
                            .any(|field| field.name == *length && matches!(field.ty.as_str(), "u32" | "usize"))
                    })
                {
                    return Err(LoadError::InvalidWebBorrow {
                        ty: ty.name.clone(),
                        pointer: slice.pointer.clone(),
                        length: slice.length.clone(),
                    });
                }
            }
            for field in &ty.fields {
                let fty = strip_pointer(&field.ty);
                if !known_types.contains(fty) {
                    return Err(LoadError::UndefinedType(field.ty.clone()));
                }
            }
        }

        for ty in &self.types {
            self.validate_borrow_tree(ty, &mut Vec::new())?;
        }

        Ok(())
    }

    pub(crate) fn contains_inline_borrows(&self, ty: &TypeDef, seen: &mut HashSet<String>) -> bool {
        if !ty.web_borrows.is_empty() {
            return true;
        }
        if !seen.insert(ty.name.clone()) {
            return false;
        }
        ty.fields
            .iter()
            .filter(|field| !field.ty.starts_with('*'))
            .any(|field| {
                self.types
                    .iter()
                    .find(|child| child.name == strip_pointer(&field.ty))
                    .is_some_and(|child| self.contains_inline_borrows(child, seen))
            })
    }

    fn validate_borrow_tree(&self, ty: &TypeDef, path: &mut Vec<String>) -> Result<(), LoadError> {
        if ty.kind == TypeKind::Callback {
            return Ok(());
        }
        let active = !path.is_empty() || self.contains_inline_borrows(ty, &mut HashSet::new());
        if !active {
            return Ok(());
        }
        for field in &ty.fields {
            if field.ty.starts_with('*') && !ty.web_borrows.iter().any(|borrow| borrow.pointer == field.name) {
                return Err(LoadError::InvalidWebBorrow {
                    ty: ty.name.clone(),
                    pointer: field.name.clone(),
                    length: None,
                });
            }
        }
        for field in &ty.fields {
            let borrow = ty.web_borrows.iter().find(|borrow| borrow.pointer == field.name);
            if field.ty.starts_with('*') && borrow.is_none() {
                continue;
            }
            let Some(child) = self.types.iter().find(|child| child.name == strip_pointer(&field.ty)) else {
                continue;
            };
            if path.len() >= 16 || child.name == ty.name || path.contains(&child.name) {
                return Err(LoadError::InvalidWebBorrow {
                    ty: ty.name.clone(),
                    pointer: field.name.clone(),
                    length: borrow.and_then(|borrow| borrow.length.clone()),
                });
            }
            path.push(ty.name.clone());
            self.validate_borrow_tree(child, path)?;
            path.pop();
        }

        Ok(())
    }
}

/// Records which descriptor first defined each symbol, so a name claimed twice
/// names both sides -- the two sources are usually different files, and after
/// the FFI domain split they are usually different crates.
#[derive(Default)]
struct SymbolOrigins {
    functions: HashMap<String, String>,
    types: HashMap<String, String>,
    managed_component_ids: HashMap<u32, String>,
    managed_component_names: HashMap<String, String>,
    material_properties: HashMap<String, String>,
}

impl SymbolOrigins {
    fn claim(&mut self, origin: &str, file: &ApiFile) -> Result<(), LoadError> {
        for func in &file.functions {
            if let Some(first) = self.functions.insert(func.name.clone(), origin.to_owned()) {
                return Err(LoadError::DuplicateFunction {
                    name: func.name.clone(),
                    first,
                    second: origin.to_owned(),
                });
            }
        }
        for ty in &file.types {
            if let Some(first) = self.types.insert(ty.name.clone(), origin.to_owned()) {
                return Err(LoadError::DuplicateType {
                    name: ty.name.clone(),
                    first,
                    second: origin.to_owned(),
                });
            }
        }
        for component in &file.managed_components {
            if let Some(first) = self.managed_component_ids.insert(component.id, origin.to_owned()) {
                return Err(LoadError::DuplicateManagedComponentId {
                    id: component.id,
                    first,
                    second: origin.to_owned(),
                });
            }
            if let Some(first) = self
                .managed_component_names
                .insert(component.name.clone(), origin.to_owned())
            {
                return Err(LoadError::DuplicateManagedComponentName {
                    name: component.name.clone(),
                    first,
                    second: origin.to_owned(),
                });
            }
        }
        for entry in &file.material_properties {
            if let Some(first) = self
                .material_properties
                .insert(entry.material.clone(), origin.to_owned())
            {
                return Err(LoadError::DuplicateMaterialProperties {
                    material: entry.material.clone(),
                    first,
                    second: origin.to_owned(),
                });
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
