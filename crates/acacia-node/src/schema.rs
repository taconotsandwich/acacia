use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_ecs::DynamicComponents;
use serde::{Deserialize, Serialize};

use crate::error::NodeError;
use crate::registry::{
    default_descriptor_ref_for_component, DeserializeFn, NodeComponentDescriptor,
    NodeComponentRegistry,
};
#[cfg(any(feature = "authoring", test))]
use crate::registry::{DefaultFn, SerializeFn};

/// Describes a component type discovered from C# reflection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentSchema {
    pub name: String,
    #[serde(default)]
    pub namespace: Option<String>,
    pub base_class: String,
    pub fields: Vec<FieldSchema>,
    /// Component names required by this component (auto-added if missing).
    #[serde(default)]
    pub requires: Vec<String>,
}

/// Describes one field on a component.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldSchema {
    pub name: String,
    pub field_type: FieldType,
    pub default_value: Option<acacia_binary::Value>,
    #[serde(default)]
    pub native_default: bool,
    pub attributes: Vec<FieldAttribute>,
}

/// An attribute attached to a component field that controls how the editor renders it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum FieldAttribute {
    Range { min: f64, max: f64 },
    Min { value: f64 },
    Max { value: f64 },
    Header { text: String },
    Tooltip { text: String },
    Space { height: f64 },
    HideInInspector,
    ShowIf { field: String },
    ReadOnly,
    Delayed,
    InspectorName { display_name: String },
    InspectorOrder { order: i32 },
    TextArea { min_lines: i32, max_lines: i32 },
    ColorUsage { show_alpha: bool, hdr: bool },
    Group { label: String },
    EndGroup,
    FilePath { filter: String },
    DirPath,
    Flags { names: Vec<String> },
}

/// Supported field types that the editor knows how to display and serialize.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldType {
    Float,
    Int,
    Bool,
    String,
    Vec2,
    Vec3,
    Vec4,
    Quat,
    Color,
    Enum(Vec<std::string::String>),
    AssetRef(std::string::String),
    EntityRef,
    ComponentRef(desc::DescriptorRef),
    U8,
    BVec3,
    U64,
}

impl ComponentSchema {
    pub fn registered_name(&self) -> String {
        match &self.namespace {
            Some(namespace) if !namespace.is_empty() => format!("{namespace}.{}", self.name),
            _ => self.name.clone(),
        }
    }

    /// Build a value table with default values for all fields in this schema.
    pub fn default_value_table(&self) -> acacia_binary::Table {
        let mut table = acacia_binary::Table::new();
        for field in &self.fields {
            if let Some(ref default) = field.default_value {
                table.insert(field.name.clone(), default.clone());
            } else if !field.native_default {
                table.insert(field.name.clone(), field.field_type.default_value());
            }
        }
        table
    }

    pub fn descriptor_key(&self) -> desc::DescriptorKey {
        desc::DescriptorKey::new(format!("script://GameAssembly/{}", self.registered_name()))
            .expect("script descriptor keys must be canonical")
    }

    pub fn descriptor_ref(&self) -> desc::DescriptorRef {
        desc::DescriptorRef::new(self.descriptor_key())
    }

    pub fn to_component_descriptor(&self) -> desc::ComponentDescriptor {
        let mut descriptor = desc::component_descriptor!(
            self.descriptor_key(),
            self.registered_name(),
            self.name.clone(),
            desc::ComponentCategory::Scripting,
            desc::ComponentClassification::authoring(),
            // Scripts derive their dimension from the C# base class
            // (`AcaciaScript` = general, `AcaciaScript2D`/`AcaciaScript3D` = 2D/3D),
            // but the source generator does not yet record it in this schema.
            // Until it does, the component descriptor stays `Any`; the editor's
            // attach-time guard reads the script's dimension from the behaviour
            // manifest instead.
            desc::ComponentDimension::Any,
        );
        descriptor.required = self
            .requires
            .iter()
            .map(|name| default_descriptor_ref_for_component(name))
            .collect();
        descriptor.fields = self
            .fields
            .iter()
            .map(FieldSchema::to_field_descriptor)
            .collect();
        descriptor
    }
}

impl FieldType {
    /// Return the default value value for this field type.
    pub fn default_value(&self) -> acacia_binary::Value {
        match self {
            FieldType::Float => acacia_binary::Value::Float(0.0),
            FieldType::Int => acacia_binary::Value::Integer(0),
            FieldType::Bool => acacia_binary::Value::Boolean(false),
            FieldType::String => acacia_binary::Value::String(std::string::String::new()),
            FieldType::U8 => acacia_binary::Value::Integer(0),
            FieldType::Vec2 => {
                acacia_binary::Value::Array(vec![acacia_binary::Value::Float(0.0); 2])
            }
            FieldType::Vec3 => {
                acacia_binary::Value::Array(vec![acacia_binary::Value::Float(0.0); 3])
            }
            FieldType::Vec4 => {
                acacia_binary::Value::Array(vec![acacia_binary::Value::Float(0.0); 4])
            }
            FieldType::Quat => acacia_binary::Value::Array(vec![
                acacia_binary::Value::Float(0.0),
                acacia_binary::Value::Float(0.0),
                acacia_binary::Value::Float(0.0),
                acacia_binary::Value::Float(1.0),
            ]),
            FieldType::Color => {
                acacia_binary::Value::Array(vec![acacia_binary::Value::Float(1.0); 4])
            }
            FieldType::Enum(variants) => {
                acacia_binary::Value::String(variants.first().cloned().unwrap_or_default())
            }
            FieldType::AssetRef(_) | FieldType::EntityRef | FieldType::ComponentRef(_) => {
                acacia_binary::Value::String(std::string::String::new())
            }
            FieldType::BVec3 => {
                acacia_binary::Value::Array(vec![acacia_binary::Value::Boolean(false); 3])
            }
            FieldType::U64 => acacia_binary::Value::Integer(0),
        }
    }

    pub fn to_descriptor_type(&self) -> desc::FieldType {
        match self {
            FieldType::Float => desc::FieldType::F32,
            FieldType::Int => desc::FieldType::I32,
            FieldType::Bool => desc::FieldType::Bool,
            FieldType::String => desc::FieldType::String,
            FieldType::Vec2 => desc::FieldType::Vec2,
            FieldType::Vec3 => desc::FieldType::Vec3,
            FieldType::Vec4 => desc::FieldType::Vec4,
            FieldType::Quat => desc::FieldType::Quat,
            FieldType::Color => desc::FieldType::Color,
            FieldType::Enum(_variants) => desc::enum_field_type!(_variants.clone()),
            FieldType::AssetRef(_) => desc::FieldType::AssetRef { asset_type: None },
            FieldType::EntityRef => desc::FieldType::EntityRef,
            FieldType::ComponentRef(component_type) => desc::FieldType::ComponentRef {
                component_type: component_type.clone(),
            },
            FieldType::U8 => desc::FieldType::U32,
            FieldType::BVec3 => desc::FieldType::Array {
                element: Box::new(desc::FieldType::Bool),
            },
            FieldType::U64 => desc::FieldType::U64,
        }
    }
}

impl FieldSchema {
    pub fn to_field_descriptor(&self) -> desc::FieldDescriptor {
        let mut descriptor = desc::field_descriptor!(
            &self.name,
            display_name_from_field(&self.name),
            self.field_type.to_descriptor_type(),
        );
        descriptor.default_value = self
            .default_value
            .as_ref()
            .and_then(|value| serde_json::to_value(value).ok())
            .map(desc::DescriptorValue);
        descriptor.attributes = self
            .attributes
            .iter()
            .map(FieldAttribute::to_descriptor_attribute)
            .collect();
        if self
            .attributes
            .iter()
            .any(|attribute| matches!(attribute, FieldAttribute::HideInInspector))
        {
            descriptor.visibility.editor_visible = false;
        }
        descriptor
    }
}

impl FieldAttribute {
    pub fn to_descriptor_attribute(&self) -> desc::FieldAttribute {
        match self {
            FieldAttribute::Range { min, max } => desc::FieldAttribute {
                name: "Range".to_string(),
                arguments: serde_json::json!({ "min": min, "max": max }),
            },
            FieldAttribute::Min { value } => desc::FieldAttribute {
                name: "Min".to_string(),
                arguments: serde_json::json!({ "value": value }),
            },
            FieldAttribute::Max { value } => desc::FieldAttribute {
                name: "Max".to_string(),
                arguments: serde_json::json!({ "value": value }),
            },
            FieldAttribute::Header { text } => desc::FieldAttribute {
                name: "Header".to_string(),
                arguments: serde_json::json!({ "text": text }),
            },
            FieldAttribute::Tooltip { text } => desc::FieldAttribute {
                name: "Tooltip".to_string(),
                arguments: serde_json::json!({ "text": text }),
            },
            FieldAttribute::Space { height } => desc::FieldAttribute {
                name: "Space".to_string(),
                arguments: serde_json::json!({ "height": height }),
            },
            FieldAttribute::ShowIf { field } => desc::FieldAttribute {
                name: "ShowIf".to_string(),
                arguments: serde_json::json!({ "field": field }),
            },
            FieldAttribute::InspectorName { display_name } => desc::FieldAttribute {
                name: "InspectorName".to_string(),
                arguments: serde_json::json!({ "displayName": display_name }),
            },
            FieldAttribute::InspectorOrder { order } => desc::FieldAttribute {
                name: "InspectorOrder".to_string(),
                arguments: serde_json::json!({ "order": order }),
            },
            FieldAttribute::TextArea {
                min_lines,
                max_lines,
            } => desc::FieldAttribute {
                name: "TextArea".to_string(),
                arguments: serde_json::json!({
                    "minLines": min_lines,
                    "maxLines": max_lines
                }),
            },
            FieldAttribute::ColorUsage { show_alpha, hdr } => desc::FieldAttribute {
                name: "ColorUsage".to_string(),
                arguments: serde_json::json!({
                    "showAlpha": show_alpha,
                    "hdr": hdr
                }),
            },
            FieldAttribute::Group { label } => desc::FieldAttribute {
                name: "Group".to_string(),
                arguments: serde_json::json!({ "label": label }),
            },
            FieldAttribute::FilePath { filter } => desc::FieldAttribute {
                name: "FilePath".to_string(),
                arguments: serde_json::json!({ "filter": filter }),
            },
            FieldAttribute::Flags { names } => desc::FieldAttribute {
                name: "Flags".to_string(),
                arguments: serde_json::json!({ "names": names }),
            },
            FieldAttribute::HideInInspector => desc::FieldAttribute::marker("HideInInspector"),
            FieldAttribute::ReadOnly => desc::FieldAttribute::marker("ReadOnly"),
            FieldAttribute::Delayed => desc::FieldAttribute::marker("Delayed"),
            FieldAttribute::EndGroup => desc::FieldAttribute::marker("EndGroup"),
            FieldAttribute::DirPath => desc::FieldAttribute::marker("DirPath"),
        }
    }
}

/// Register schema-driven components with the `NodeComponentRegistry`.
///
/// Each discovered schema gets a pair of serialize/deserialize closures that
/// read from and write to the `DynamicComponents` bag on each entity.
pub fn register_schema_components(
    schemas: &[ComponentSchema],
    registry: &mut NodeComponentRegistry,
) {
    for schema in schemas {
        let registered_name = schema.registered_name();
        if registry.get_by_name(&registered_name).is_some() {
            continue;
        }

        let schema_name: &'static str = Box::leak(registered_name.into_boxed_str());
        let type_id = component_type_id_from_name(schema_name);
        let default_table = schema.default_value_table();
        let requires: Vec<&'static str> = schema
            .requires
            .iter()
            .map(|name| Box::leak(name.clone().into_boxed_str()) as &'static str)
            .collect();

        let default_for_deser = default_table.clone();
        let deserialize_fn: DeserializeFn = Arc::new(move |world, entity, value| {
            let table = value
                .as_table()
                .ok_or_else(|| NodeError::ComponentDeserialize {
                    component: schema_name.to_string(),
                    message: "expected value table".to_string(),
                })?;

            if world.get_component::<DynamicComponents>(entity).is_none() {
                DynamicComponents::register(world);
                world.add_component(entity, DynamicComponents::default());
            }
            let dc = world
                .get_component_mut::<DynamicComponents>(entity)
                .unwrap();

            let mut merged = default_for_deser.clone();
            for (k, v) in table {
                merged.insert(k.clone(), v.clone());
            }
            dc.set(schema_name.to_string(), merged);
            Ok(())
        });

        let descriptor = NodeComponentDescriptor::with_component_descriptor(
            schema_name,
            schema.to_component_descriptor(),
            type_id,
            deserialize_fn,
            requires,
        );
        #[cfg(any(feature = "authoring", test))]
        let descriptor = {
            let serialize_fn: SerializeFn = Arc::new(move |world, entity| {
                let Some(dc) = world.get_component::<DynamicComponents>(entity) else {
                    return Ok(None);
                };
                Ok(dc
                    .get(schema_name)
                    .map(|table| acacia_binary::Value::Table(table.clone())))
            });
            let default_table_for_default_fn = default_table;
            let default_fn: DefaultFn = Arc::new(move || {
                Ok(acacia_binary::Value::Table(
                    default_table_for_default_fn.clone(),
                ))
            });
            descriptor.with_authoring(serialize_fn, Some(default_fn))
        };
        registry.register_custom(descriptor);
    }
}

fn display_name_from_field(name: &str) -> String {
    let mut result = String::new();
    let mut previous_was_lower = false;

    for ch in name.chars() {
        if ch == '_' || ch == '-' {
            if !result.ends_with(' ') && !result.is_empty() {
                result.push(' ');
            }
            previous_was_lower = false;
            continue;
        }

        if ch.is_uppercase() && previous_was_lower {
            result.push(' ');
        }
        result.push(ch);
        previous_was_lower = ch.is_lowercase() || ch.is_ascii_digit();
    }

    if result.is_empty() {
        name.to_string()
    } else {
        let mut chars = result.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => result,
        }
    }
}

/// Build a deterministic `ComponentTypeId` from a component name by hashing it.
pub fn component_type_id_from_name(name: &str) -> ComponentTypeId {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut hasher);
    let hash = hasher.finish() as usize;
    ComponentTypeId(hash | (1usize << (usize::BITS - 1)))
}

#[cfg(test)]
#[path = "schema/tests.rs"]
mod tests;
