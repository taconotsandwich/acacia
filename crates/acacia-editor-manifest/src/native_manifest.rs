//! Rendering editor metadata from published script documents.

use std::fmt;
use std::path::{Path, PathBuf};

use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension, DescriptorError,
    DescriptorKey, DescriptorRef, DescriptorValue, FieldAttribute, FieldDescriptor, FieldType, FieldVisibility,
};
use acacia_api_manifest::{
    NATIVE_BEHAVIOR_MANIFEST_FILE, NATIVE_DATA_MANIFEST_FILE, NATIVE_MANIFEST_SCHEMA, NativeBehaviorEntry,
    NativeBehaviorManifest, NativeDataEntry, NativeDataManifest,
};
use acacia_script_manifest::{DataJson, FieldJson, FieldKind, ScriptJson, ScriptManifestJson};
use serde::Serialize;

/// Failure lowering or writing native script manifests.
#[derive(Debug)]
pub enum NativeManifestError {
    InvalidDescriptorKey {
        owner: String,
        source: DescriptorError,
    },
    InvalidRequiredComponent {
        script: String,
        required: String,
    },
    InvalidDescriptor {
        script: String,
        source: DescriptorError,
    },
    HiddenScriptWithMenu {
        script: String,
        menu: String,
    },
    InvalidMenuPath {
        script: String,
        menu: String,
    },
    UnknownFieldKind {
        owner: String,
        field: String,
        kind: String,
    },
    MissingAssetRefType {
        owner: String,
        field: String,
    },
    InvalidAssetRefType {
        owner: String,
        field: String,
        asset_type: String,
        source: Box<DescriptorError>,
    },
    Serialize {
        kind: &'static str,
        source: serde_json::Error,
    },
    CreateDir {
        kind: &'static str,
        path: PathBuf,
        source: std::io::Error,
    },
    WriteFile {
        kind: &'static str,
        path: PathBuf,
        source: std::io::Error,
    },
}

impl fmt::Display for NativeManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDescriptorKey { owner, source } => {
                write!(f, "{owner}: not a descriptor key: {source}")
            }
            Self::InvalidRequiredComponent { script, required } => {
                write!(f, "{script}: requires {required:?}, not a component name")
            }
            Self::InvalidDescriptor { script, source } => write!(f, "{script}: {source}"),
            Self::HiddenScriptWithMenu { script, menu } => {
                write!(
                    f,
                    "{script}: a script hidden from the menu cannot name the menu path {menu:?}"
                )
            }
            Self::InvalidMenuPath { script, menu } => {
                write!(f, "{script}: menu path {menu:?} has an empty or padded segment")
            }
            Self::UnknownFieldKind { owner, field, kind } => {
                write!(f, "{owner}.{field}: unknown field kind '{kind}'")
            }
            Self::MissingAssetRefType { owner, field } => {
                write!(f, "{owner}.{field}: an asset reference field names no asset type")
            }
            Self::InvalidAssetRefType {
                owner,
                field,
                asset_type,
                source,
            } => write!(
                f,
                "{owner}.{field}: asset type '{asset_type}' is not a descriptor key: {source}"
            ),
            Self::Serialize { kind, source } => write!(f, "serialize native {kind} manifest: {source}"),
            Self::CreateDir { kind, path, source } => {
                write!(
                    f,
                    "create native {kind} manifest directory {}: {source}",
                    path.display()
                )
            }
            Self::WriteFile { kind, path, source } => {
                write!(f, "write native {kind} manifest {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for NativeManifestError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidDescriptorKey { source, .. } | Self::InvalidDescriptor { source, .. } => Some(source),
            Self::InvalidAssetRefType { source, .. } => Some(source.as_ref()),
            Self::Serialize { source, .. } => Some(source),
            Self::CreateDir { source, .. } | Self::WriteFile { source, .. } => Some(source),
            Self::InvalidRequiredComponent { .. }
            | Self::HiddenScriptWithMenu { .. }
            | Self::InvalidMenuPath { .. }
            | Self::UnknownFieldKind { .. }
            | Self::MissingAssetRefType { .. } => None,
        }
    }
}

/// The descriptor key prefix of a Rust script or inspector attribute:
/// `script://Rust/<crate>::<Type>`. C# ones sit under `script://GameAssembly/`,
/// so the two never collide.
const SCRIPT_KEY_PREFIX: &str = "script://Rust/";

/// Write both manifests from the script manifests `documents` publish.
///
/// Documents and registry projections use the same validation and field shapes.
pub fn write_documents(documents: &[ScriptManifestJson], scripts_dir: &Path) -> Result<(), NativeManifestError> {
    let behaviors = documents
        .iter()
        .flat_map(|document| document.scripts.iter())
        .map(document_behavior)
        .collect::<Result<Vec<_>, NativeManifestError>>()?;
    let types = documents
        .iter()
        .flat_map(|document| document.data.iter())
        .map(document_data)
        .collect::<Result<Vec<_>, NativeManifestError>>()?;
    write_behavior_manifest(behaviors, scripts_dir)?;
    write_data_manifest(types, scripts_dir)
}

fn write_manifest_file<T: Serialize>(
    kind: &'static str,
    file_name: &str,
    manifest: &T,
    scripts_dir: &Path,
) -> Result<(), NativeManifestError> {
    let json =
        serde_json::to_string_pretty(manifest).map_err(|source| NativeManifestError::Serialize { kind, source })?;
    std::fs::create_dir_all(scripts_dir).map_err(|source| NativeManifestError::CreateDir {
        kind,
        path: scripts_dir.to_path_buf(),
        source,
    })?;
    let path = scripts_dir.join(file_name);
    std::fs::write(&path, json).map_err(|source| NativeManifestError::WriteFile { kind, path, source })
}

fn write_behavior_manifest(
    mut behaviors: Vec<NativeBehaviorEntry>,
    scripts_dir: &Path,
) -> Result<(), NativeManifestError> {
    behaviors.sort_by(|left, right| {
        left.full_name
            .cmp(&right.full_name)
            .then(left.type_id.cmp(&right.type_id))
    });
    let manifest = NativeBehaviorManifest {
        schema_version: NATIVE_MANIFEST_SCHEMA,
        behaviors,
    };
    write_manifest_file("behavior", NATIVE_BEHAVIOR_MANIFEST_FILE, &manifest, scripts_dir)
}

fn write_data_manifest(mut types: Vec<NativeDataEntry>, scripts_dir: &Path) -> Result<(), NativeManifestError> {
    types.sort_by(|left, right| {
        left.full_name
            .cmp(&right.full_name)
            .then(left.type_id.cmp(&right.type_id))
    });
    let manifest = NativeDataManifest {
        schema_version: NATIVE_MANIFEST_SCHEMA,
        types,
    };
    write_manifest_file("data", NATIVE_DATA_MANIFEST_FILE, &manifest, scripts_dir)
}

fn document_behavior(script: &ScriptJson) -> Result<NativeBehaviorEntry, NativeManifestError> {
    let full_name = script.name.clone();
    let name = short_name(&full_name);
    Ok(NativeBehaviorEntry {
        descriptor: script_descriptor(script, &name)?,
        name,
        full_name,
        type_id: script.type_id,
        callback_mask: script.callback_mask,
        former_names: script.former_names.clone(),
    })
}

/// The component descriptor of one Rust script. A Rust script authors no node
/// dimension, so it attaches to any node, as a C# `AcaciaScript` does.
fn script_descriptor(script: &ScriptJson, name: &str) -> Result<ComponentDescriptor, NativeManifestError> {
    let key = DescriptorKey::new(format!("{SCRIPT_KEY_PREFIX}{}", script.name)).map_err(|source| {
        NativeManifestError::InvalidDescriptorKey {
            owner: script.name.clone(),
            source,
        }
    })?;
    let (category, display_name) = menu_place(script, name)?;
    let classification = if script.hide_in_menu {
        ComponentClassification {
            authoring: false,
            hidden: true,
            ..ComponentClassification::authoring()
        }
    } else {
        ComponentClassification::authoring()
    };
    let mut descriptor = ComponentDescriptor::new(key, name, ComponentDimension::Any).with_authoring(
        display_name,
        category,
        classification,
    );
    descriptor.menu_order = script.menu_order;
    descriptor.help_url = script.help_url.clone();
    descriptor.icon = Some(
        script
            .icon
            .clone()
            .unwrap_or_else(|| acacia_api_desc::EditorIcons::SCRIPT.into()),
    );
    descriptor.selection_base = script.selection_base;
    descriptor.required = script
        .requires
        .iter()
        .map(|required| {
            required_ref(required).ok_or_else(|| NativeManifestError::InvalidRequiredComponent {
                script: script.name.clone(),
                required: required.clone(),
            })
        })
        .collect::<Result<_, _>>()?;
    descriptor.fields = document_fields(&script.fields, &script.name)?;
    descriptor
        .validate()
        .map_err(|source| NativeManifestError::InvalidDescriptor {
            script: script.name.clone(),
            source,
        })?;
    Ok(descriptor)
}

/// What one name a script requires refers to: a derived `<crate>::<Type>`
/// name is that Rust script, and a plain identifier is the engine component
/// registered under it, keyed the way the node registry keys it.
fn required_ref(name: &str) -> Option<DescriptorRef> {
    if name.contains("::") {
        return DescriptorKey::new(format!("{SCRIPT_KEY_PREFIX}{name}"))
            .ok()
            .map(DescriptorRef::new);
    }
    let identifier = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    identifier.then(|| acacia_api_desc::default_descriptor_ref_for_component(name))
}

/// The category and display name a script's menu path places it under:
/// `Group/Name` is the custom category `Group` and the name `Name` (a group
/// may itself hold `/`), a one-segment path is that name in the Scripting
/// category, and no path keeps the type's short name there.
fn menu_place(script: &ScriptJson, name: &str) -> Result<(ComponentCategory, String), NativeManifestError> {
    let Some(path) = script.menu.as_deref() else {
        return Ok((ComponentCategory::Scripting, name.to_owned()));
    };
    if script.hide_in_menu {
        return Err(NativeManifestError::HiddenScriptWithMenu {
            script: script.name.clone(),
            menu: path.to_owned(),
        });
    }
    if path
        .split('/')
        .any(|segment| segment.trim().is_empty() || segment.trim() != segment)
    {
        return Err(NativeManifestError::InvalidMenuPath {
            script: script.name.clone(),
            menu: path.to_owned(),
        });
    }
    Ok(match path.rsplit_once('/') {
        Some((group, display)) => (ComponentCategory::Custom(group.to_owned()), display.to_owned()),
        None => (ComponentCategory::Scripting, path.to_owned()),
    })
}

fn document_data(data: &DataJson) -> Result<NativeDataEntry, NativeManifestError> {
    let fields = document_fields(&data.fields, &data.name)?;
    let full_name = data.name.clone();
    Ok(NativeDataEntry {
        name: data_header(&full_name).to_owned(),
        full_name,
        type_id: data.type_id,
        fields,
    })
}

/// The header a data type's `.acaciadata` files give: the last `.` segment of its
/// canonical name, as a managed data class gives its simple name. A derived
/// `<crate>::<Ident>` name has no `.` and is its own header.
fn data_header(full_name: &str) -> &str {
    full_name.rsplit('.').next().unwrap_or(full_name)
}

fn short_name(full_name: &str) -> String {
    full_name.rsplit("::").next().unwrap_or(full_name).to_owned()
}

/// The same fields taken off a published document. Nothing here is trusted the
/// way a registered record is: an unreadable field names its owner and fails the
/// refresh rather than reaching the inspector as a wrong type.
fn document_fields(fields: &[FieldJson], owner: &str) -> Result<Vec<FieldDescriptor>, NativeManifestError> {
    fields
        .iter()
        .map(|field| {
            let kind = FieldKind::from_name(&field.kind).ok_or_else(|| NativeManifestError::UnknownFieldKind {
                owner: owner.to_owned(),
                field: field.name.clone(),
                kind: field.kind.clone(),
            })?;
            let ty = field_type_for(kind, field, owner)?;
            let attributes: Vec<FieldAttribute> = field
                .attributes
                .iter()
                .map(|attribute| FieldAttribute {
                    name: attribute_name(&attribute.name),
                    arguments: attribute.arguments.clone(),
                })
                .collect();
            let hidden = attributes.iter().any(|attribute| attribute.name == HIDE_IN_INSPECTOR);
            Ok(FieldDescriptor {
                name: field.name.clone(),
                display_name: display_name(&field.name),
                default_value: field.default.clone().map(DescriptorValue),
                ty,
                attributes,
                former_names: field.former_names.clone(),
                visibility: FieldVisibility {
                    editor_visible: !hidden,
                    ..FieldVisibility::default()
                },
            })
        })
        .collect()
}

/// The descriptor name of a field attribute the document names `name`: a
/// `<crate>::<Type>` name is a Rust inspector attribute, keyed
/// `script://Rust/<crate>::<Type>` as a C# one is keyed
/// `script://GameAssembly/<FullName>`; any other is the C# attribute name.
fn attribute_name(name: &str) -> String {
    if !name.starts_with("script://") && name.contains("::") {
        format!("{SCRIPT_KEY_PREFIX}{name}")
    } else {
        name.to_owned()
    }
}

/// The attribute that keeps a field out of the inspector; it still
/// serializes and stays visible to scripts.
const HIDE_IN_INSPECTOR: &str = "HideInInspector";

/// The inspector label of a field named `name`, by the rule the C# generator
/// applies to a C# script's fields: `_` and `-` become one space, a capital
/// after a lowercase letter or digit starts a new word, and the first
/// character is capitalized. `max_health` reads "Max health".
fn display_name(name: &str) -> String {
    let mut label = String::with_capacity(name.len());
    let mut previous_was_lower = false;
    for ch in name.chars() {
        if ch == '_' || ch == '-' {
            if !label.is_empty() && !label.ends_with(' ') {
                label.push(' ');
            }
            previous_was_lower = false;
            continue;
        }
        if ch.is_uppercase() && previous_was_lower {
            label.push(' ');
        }
        label.push(ch);
        previous_was_lower = ch.is_lowercase() || ch.is_numeric();
    }
    let mut chars = label.chars();
    match chars.next() {
        None => name.to_owned(),
        Some(first) => {
            let mut upper = first.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(single), None) => core::iter::once(single).chain(chars).collect(),
                _ => label,
            }
        }
    }
}

/// The editor-facing type of one `#[field]`. A collection field records its
/// *element* kind and its container, so the array wrapper is rebuilt here
/// rather than carried as a distinct kind by either producer. A struct field's
/// members become the table's own field descriptors, an enum's variants its
/// choices; a dictionary is a table of its `Key` and `Value`.
fn field_type_for(kind: FieldKind, field: &FieldJson, owner: &str) -> Result<FieldType, NativeManifestError> {
    let element = match kind {
        FieldKind::Table => FieldType::Table {
            fields: document_fields(&field.fields, &format!("{owner}.{}", field.name))?,
        },
        FieldKind::Enum => FieldType::Enum {
            variants: field.variants.clone(),
            values: Vec::new(),
        },
        FieldKind::Bool => FieldType::Bool,
        FieldKind::I8 | FieldKind::I16 | FieldKind::I32 => FieldType::I32,
        FieldKind::I64 => FieldType::I64,
        FieldKind::U8 | FieldKind::U16 | FieldKind::U32 => FieldType::U32,
        FieldKind::U64 => FieldType::U64,
        FieldKind::F32 => FieldType::F32,
        FieldKind::F64 => FieldType::F64,
        FieldKind::Char | FieldKind::String => FieldType::String,
        FieldKind::Vec2 => FieldType::Vec2,
        FieldKind::Vec3 => FieldType::Vec3,
        FieldKind::Vec4 => FieldType::Vec4,
        FieldKind::Quat => FieldType::Quat,
        FieldKind::NodeRef => FieldType::EntityRef,
        FieldKind::AssetRef => {
            let name = field
                .asset_type
                .as_deref()
                .ok_or_else(|| NativeManifestError::MissingAssetRefType {
                    owner: owner.to_owned(),
                    field: field.name.clone(),
                })?;
            let key = DescriptorKey::new(name).map_err(|source| NativeManifestError::InvalidAssetRefType {
                owner: owner.to_owned(),
                field: field.name.clone(),
                asset_type: name.to_owned(),
                source: Box::new(source),
            })?;
            FieldType::AssetRef {
                asset_type: Some(DescriptorRef::new(key)),
            }
        }
    };
    // A set and a dictionary of `{ Key, Value }` rows are arrays to the editor,
    // as a C# script's descriptor carries them.
    Ok(if !field.container.is_single() {
        FieldType::Array {
            element: Box::new(element),
        }
    } else {
        element
    })
}

/// Write the behavior half of a registry projection, without creating a data manifest.
pub fn write_behavior(scripts: &[ScriptJson], scripts_dir: &Path) -> Result<(), NativeManifestError> {
    let behaviors = scripts.iter().map(document_behavior).collect::<Result<_, _>>()?;
    write_behavior_manifest(behaviors, scripts_dir)
}

/// Write the data half of a registry projection, without creating a behavior manifest.
pub fn write_data(data: &[DataJson], scripts_dir: &Path) -> Result<(), NativeManifestError> {
    let types = data.iter().map(document_data).collect::<Result<_, _>>()?;
    write_data_manifest(types, scripts_dir)
}

#[cfg(test)]
#[path = "tests/native_manifest.rs"]
mod tests;
