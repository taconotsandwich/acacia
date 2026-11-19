//! Rendering editor metadata from published script documents.

use std::path::Path;

use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, DescriptorRef, DescriptorValue, FieldAttribute, FieldDescriptor, FieldType,
    FieldVisibility,
};
use acacia_script_manifest::{DataJson, FieldJson, FieldKind, ScriptJson, ScriptManifestJson};
use serde::Serialize;

const SCHEMA_VERSION: u32 = 1;
/// The descriptor key prefix of a Rust script or inspector attribute:
/// `script://Rust/<crate>::<Type>`. C# ones sit under `script://GameAssembly/`,
/// so the two never collide.
const SCRIPT_KEY_PREFIX: &str = "script://Rust/";
pub(super) const FILE_NAME: &str = "native_behavior_manifest.json";
pub(super) const DATA_FILE_NAME: &str = "native_data_manifest.json";

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct NativeBehaviorManifest {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    behaviors: Vec<NativeBehaviorEntry>,
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct NativeBehaviorEntry {
    #[serde(rename = "fullName")]
    full_name: String,
    name: String,
    #[serde(rename = "typeId")]
    type_id: u64,
    #[serde(rename = "callbackMask")]
    callback_mask: u16,
    /// The script's former `<crate>::<Type>` names; omitted when it has none.
    #[serde(rename = "formerNames", skip_serializing_if = "Vec::is_empty")]
    former_names: Vec<String>,
    /// The script's whole component descriptor, the same shape a C# script's
    /// descriptor manifest carries: presentation, classification, dimension
    /// and fields.
    descriptor: ComponentDescriptor,
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct NativeDataManifest {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    types: Vec<NativeDataEntry>,
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct NativeDataEntry {
    #[serde(rename = "fullName")]
    full_name: String,
    name: String,
    #[serde(rename = "typeId")]
    type_id: u64,
    fields: Vec<FieldDescriptor>,
}

/// Write both manifests from the script manifests `documents` publish.
///
/// Documents and registry projections use the same validation and field shapes.
pub fn write_documents(documents: &[ScriptManifestJson], scripts_dir: &Path) -> Result<(), String> {
    let behaviors = documents
        .iter()
        .flat_map(|document| document.scripts.iter())
        .map(document_behavior)
        .collect::<Result<Vec<_>, String>>()?;
    let types = documents
        .iter()
        .flat_map(|document| document.data.iter())
        .map(document_data)
        .collect::<Result<Vec<_>, String>>()?;
    write_behavior_manifest(behaviors, scripts_dir)?;
    write_data_manifest(types, scripts_dir)
}

fn write_behavior_manifest(
    mut behaviors: Vec<NativeBehaviorEntry>,
    scripts_dir: &Path,
) -> Result<(), String> {
    behaviors.sort_by(|left, right| {
        left.full_name
            .cmp(&right.full_name)
            .then(left.type_id.cmp(&right.type_id))
    });
    let manifest = NativeBehaviorManifest {
        schema_version: SCHEMA_VERSION,
        behaviors,
    };
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("serialize native behavior manifest: {error}"))?;
    std::fs::create_dir_all(scripts_dir).map_err(|error| {
        format!(
            "create native behavior manifest directory {}: {error}",
            scripts_dir.display()
        )
    })?;
    let path = scripts_dir.join(FILE_NAME);
    std::fs::write(&path, json)
        .map_err(|error| format!("write native behavior manifest {}: {error}", path.display()))
}

fn write_data_manifest(mut types: Vec<NativeDataEntry>, scripts_dir: &Path) -> Result<(), String> {
    types.sort_by(|left, right| {
        left.full_name
            .cmp(&right.full_name)
            .then(left.type_id.cmp(&right.type_id))
    });
    let manifest = NativeDataManifest {
        schema_version: SCHEMA_VERSION,
        types,
    };
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|error| format!("serialize native data manifest: {error}"))?;
    std::fs::create_dir_all(scripts_dir).map_err(|error| {
        format!(
            "create native data manifest directory {}: {error}",
            scripts_dir.display()
        )
    })?;
    let path = scripts_dir.join(DATA_FILE_NAME);
    std::fs::write(&path, json)
        .map_err(|error| format!("write native data manifest {}: {error}", path.display()))
}

fn document_behavior(script: &ScriptJson) -> Result<NativeBehaviorEntry, String> {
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
fn script_descriptor(script: &ScriptJson, name: &str) -> Result<ComponentDescriptor, String> {
    let key = DescriptorKey::new(format!("{SCRIPT_KEY_PREFIX}{}", script.name))
        .map_err(|error| format!("{}: not a descriptor key: {error}", script.name))?;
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
    let mut descriptor = ComponentDescriptor::new(key, name, ComponentDimension::Any)
        .with_authoring(display_name, category, classification);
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
            required_ref(required).ok_or_else(|| {
                format!(
                    "{}: requires {required:?}, not a component name",
                    script.name
                )
            })
        })
        .collect::<Result<_, _>>()?;
    descriptor.fields = document_fields(&script.fields, &script.name)?;
    descriptor
        .validate()
        .map_err(|error| format!("{}: {error}", script.name))?;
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
    identifier.then(|| acacia_node::default_descriptor_ref_for_component(name))
}

/// The category and display name a script's menu path places it under:
/// `Group/Name` is the custom category `Group` and the name `Name` (a group
/// may itself hold `/`), a one-segment path is that name in the Scripting
/// category, and no path keeps the type's short name there.
fn menu_place(script: &ScriptJson, name: &str) -> Result<(ComponentCategory, String), String> {
    let Some(path) = script.menu.as_deref() else {
        return Ok((ComponentCategory::Scripting, name.to_owned()));
    };
    if script.hide_in_menu {
        return Err(format!(
            "{}: a script hidden from the menu cannot name the menu path {path:?}",
            script.name
        ));
    }
    if path
        .split('/')
        .any(|segment| segment.trim().is_empty() || segment.trim() != segment)
    {
        return Err(format!(
            "{}: menu path {path:?} has an empty or padded segment",
            script.name
        ));
    }
    Ok(match path.rsplit_once('/') {
        Some((group, display)) => (
            ComponentCategory::Custom(group.to_owned()),
            display.to_owned(),
        ),
        None => (ComponentCategory::Scripting, path.to_owned()),
    })
}

fn document_data(data: &DataJson) -> Result<NativeDataEntry, String> {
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
    full_name
        .rsplit("::")
        .next()
        .unwrap_or(full_name)
        .to_owned()
}

/// The same fields taken off a published document. Nothing here is trusted the
/// way a registered record is: an unreadable field names its owner and fails the
/// refresh rather than reaching the inspector as a wrong type.
fn document_fields(fields: &[FieldJson], owner: &str) -> Result<Vec<FieldDescriptor>, String> {
    fields
        .iter()
        .map(|field| {
            let kind = FieldKind::from_name(&field.kind).ok_or_else(|| {
                format!(
                    "{owner}.{}: unknown field kind '{}'",
                    field.name, field.kind
                )
            })?;
            let ty = field_type_for(kind, field, owner)
                .map_err(|error| format!("{owner}.{}: {error}", field.name))?;
            let attributes: Vec<FieldAttribute> = field
                .attributes
                .iter()
                .map(|attribute| FieldAttribute {
                    name: attribute_name(&attribute.name),
                    arguments: attribute.arguments.clone(),
                })
                .collect();
            let hidden = attributes
                .iter()
                .any(|attribute| attribute.name == HIDE_IN_INSPECTOR);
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
fn field_type_for(kind: FieldKind, field: &FieldJson, owner: &str) -> Result<FieldType, String> {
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
                .ok_or_else(|| "an asset reference field names no asset type".to_owned())?;
            let key = DescriptorKey::new(name)
                .map_err(|error| format!("asset type '{name}' is not a descriptor key: {error}"))?;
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
pub fn write_behavior(scripts: &[ScriptJson], scripts_dir: &Path) -> Result<(), String> {
    let behaviors = scripts
        .iter()
        .map(document_behavior)
        .collect::<Result<_, _>>()?;
    write_behavior_manifest(behaviors, scripts_dir)
}

/// Write the data half of a registry projection, without creating a behavior manifest.
pub fn write_data(data: &[DataJson], scripts_dir: &Path) -> Result<(), String> {
    let types = data.iter().map(document_data).collect::<Result<_, _>>()?;
    write_data_manifest(types, scripts_dir)
}

#[cfg(test)]
#[path = "tests/native_manifest.rs"]
mod tests;
