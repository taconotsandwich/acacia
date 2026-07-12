use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_ecs::DynamicComponents;
use serde::{Deserialize, Serialize};

use crate::error::NodeError;
use crate::registry::{
    default_descriptor_ref_for_component, DefaultFn, DeserializeFn, NodeComponentDescriptor,
    NodeComponentRegistry, SerializeFn,
};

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
    pub default_value: Option<toml::Value>,
    #[serde(default)]
    pub native_default: bool,
    #[serde(default)]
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

    /// Build a TOML table with default values for all fields in this schema.
    pub fn default_toml_table(&self) -> toml::map::Map<std::string::String, toml::Value> {
        let mut table = toml::map::Map::new();
        for field in &self.fields {
            if let Some(ref default) = field.default_value {
                table.insert(field.name.clone(), default.clone());
            } else if !field.native_default {
                table.insert(field.name.clone(), field.field_type.default_toml_value());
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
        let mut descriptor = desc::ComponentDescriptor::new(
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
    /// Return the default TOML value for this field type.
    pub fn default_toml_value(&self) -> toml::Value {
        match self {
            FieldType::Float => toml::Value::Float(0.0),
            FieldType::Int => toml::Value::Integer(0),
            FieldType::Bool => toml::Value::Boolean(false),
            FieldType::String => toml::Value::String(std::string::String::new()),
            FieldType::U8 => toml::Value::Integer(0),
            FieldType::Vec2 => toml::Value::Array(vec![toml::Value::Float(0.0); 2]),
            FieldType::Vec3 => toml::Value::Array(vec![toml::Value::Float(0.0); 3]),
            FieldType::Vec4 => toml::Value::Array(vec![toml::Value::Float(0.0); 4]),
            FieldType::Quat => toml::Value::Array(vec![
                toml::Value::Float(0.0),
                toml::Value::Float(0.0),
                toml::Value::Float(0.0),
                toml::Value::Float(1.0),
            ]),
            FieldType::Color => toml::Value::Array(vec![toml::Value::Float(1.0); 4]),
            FieldType::Enum(variants) => {
                toml::Value::String(variants.first().cloned().unwrap_or_default())
            }
            FieldType::AssetRef(_) | FieldType::EntityRef | FieldType::ComponentRef(_) => {
                toml::Value::String(std::string::String::new())
            }
            FieldType::BVec3 => toml::Value::Array(vec![toml::Value::Boolean(false); 3]),
            FieldType::U64 => toml::Value::Integer(0),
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
            FieldType::Enum(variants) => desc::FieldType::Enum {
                variants: variants.clone(),
            },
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
        let mut descriptor = desc::FieldDescriptor::new(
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
        let default_table = schema.default_toml_table();
        let requires: Vec<&'static str> = schema
            .requires
            .iter()
            .map(|name| Box::leak(name.clone().into_boxed_str()) as &'static str)
            .collect();

        let serialize_fn: SerializeFn = Arc::new(move |world, entity| {
            let dc = world.get_component::<DynamicComponents>(entity)?;
            let table = dc.get(schema_name)?;
            Some(toml::Value::Table(table.clone()))
        });

        let default_for_deser = default_table.clone();
        let deserialize_fn: DeserializeFn = Arc::new(move |world, entity, value| {
            let table = value
                .as_table()
                .ok_or_else(|| NodeError::ComponentDeserialize {
                    component: schema_name.to_string(),
                    message: "expected TOML table".to_string(),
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

        let default_table_for_default_fn = default_table;
        let default_fn: Option<DefaultFn> = Some(Arc::new(move || {
            toml::Value::Table(default_table_for_default_fn.clone())
        }));

        registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
            schema_name,
            schema.to_component_descriptor(),
            type_id,
            serialize_fn,
            deserialize_fn,
            default_fn,
            requires,
        ));
    }
}

pub fn descriptor_manifest_from_schemas(schemas: &[ComponentSchema]) -> desc::DescriptorManifest {
    desc::DescriptorManifest {
        schema_version: desc::DescriptorManifest::SCHEMA_VERSION,
        components: schemas
            .iter()
            .map(ComponentSchema::to_component_descriptor)
            .collect(),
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
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[derive(serde::Deserialize)]
    struct ReferenceFieldTypeFixture {
        #[serde(rename = "descriptorTypes")]
        descriptor_types: BTreeMap<String, desc::FieldType>,
        #[serde(rename = "componentSchemaTypes")]
        component_schema_types: BTreeMap<String, FieldType>,
    }

    fn sample_schema_json() -> &'static str {
        r#"{
            "name": "HealthComponent",
            "base_class": "Component",
            "fields": [
                { "name": "max_hp", "field_type": "Float", "default_value": 100.0 },
                { "name": "current_hp", "field_type": "Float", "default_value": null },
                { "name": "is_alive", "field_type": "Bool", "default_value": true },
                { "name": "label", "field_type": "String", "default_value": "player" },
                { "name": "position", "field_type": "Vec3", "default_value": null },
                { "name": "team", "field_type": { "Enum": ["Red", "Blue", "Green"] }, "default_value": null }
            ]
        }"#
    }

    #[test]
    fn deserialize_component_schema_from_json() {
        let schema: ComponentSchema =
            serde_json::from_str(sample_schema_json()).expect("failed to deserialize schema");

        assert_eq!(schema.name, "HealthComponent");
        assert_eq!(schema.base_class, "Component");
        assert_eq!(schema.fields.len(), 6);
        assert_eq!(schema.fields[0].name, "max_hp");
        assert_eq!(schema.fields[0].field_type, FieldType::Float);
        assert_eq!(
            schema.fields[5].field_type,
            FieldType::Enum(vec!["Red".into(), "Blue".into(), "Green".into()])
        );
    }

    #[test]
    fn generated_reference_field_type_fixture_parses_in_rust() {
        let fixture: ReferenceFieldTypeFixture = serde_json::from_str(include_str!(
            "../../../dotnet/Acacia/Engine/Tests/Fixtures/reference_field_types.json"
        ))
        .unwrap();
        let camera =
            desc::DescriptorRef::new(desc::DescriptorKey::new("acacia.render3d.Camera3D").unwrap());
        let script = desc::DescriptorRef::new(
            desc::DescriptorKey::new("script://GameAssembly/MyGame.OtherScript").unwrap(),
        );

        assert_eq!(
            fixture.descriptor_types["TargetNode"],
            desc::FieldType::EntityRef
        );
        assert_eq!(
            fixture.descriptor_types["TargetCamera"],
            desc::FieldType::ComponentRef {
                component_type: camera.clone(),
            }
        );
        assert_eq!(
            fixture.descriptor_types["TargetScript"],
            desc::FieldType::ComponentRef {
                component_type: script.clone(),
            }
        );
        assert_eq!(
            fixture.descriptor_types["TargetNodes"],
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::EntityRef),
            }
        );
        assert_eq!(
            fixture.descriptor_types["TargetCameras"],
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::ComponentRef {
                    component_type: camera.clone(),
                }),
            }
        );
        assert_eq!(
            fixture.descriptor_types["TargetScripts"],
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::ComponentRef {
                    component_type: script.clone(),
                }),
            }
        );
        assert_eq!(
            fixture.component_schema_types["TargetNode"],
            FieldType::EntityRef
        );
        assert_eq!(
            fixture.component_schema_types["TargetCamera"],
            FieldType::ComponentRef(camera)
        );
        assert_eq!(
            fixture.component_schema_types["TargetScript"],
            FieldType::ComponentRef(script)
        );
    }

    #[test]
    fn default_toml_table_uses_explicit_defaults() {
        let schema: ComponentSchema =
            serde_json::from_str(sample_schema_json()).expect("failed to deserialize schema");
        let table = schema.default_toml_table();

        assert_eq!(table.get("max_hp").unwrap().as_float(), Some(100.0));
        assert_eq!(table.get("is_alive").unwrap().as_bool(), Some(true));
        assert_eq!(table.get("label").unwrap().as_str(), Some("player"));
    }

    #[test]
    fn default_toml_table_falls_back_to_type_defaults() {
        let schema: ComponentSchema =
            serde_json::from_str(sample_schema_json()).expect("failed to deserialize schema");
        let table = schema.default_toml_table();

        assert_eq!(table.get("current_hp").unwrap().as_float(), Some(0.0));

        let position = table
            .get("position")
            .unwrap()
            .as_array()
            .expect("expected array");
        assert_eq!(position.len(), 3);
        for v in position {
            assert_eq!(v.as_float(), Some(0.0));
        }

        assert_eq!(table.get("team").unwrap().as_str(), Some("Red"));
    }

    #[test]
    fn field_type_default_float() {
        assert_eq!(
            FieldType::Float.default_toml_value(),
            toml::Value::Float(0.0)
        );
    }

    #[test]
    fn field_type_default_int() {
        assert_eq!(FieldType::Int.default_toml_value(), toml::Value::Integer(0));
    }

    #[test]
    fn field_type_default_bool() {
        assert_eq!(
            FieldType::Bool.default_toml_value(),
            toml::Value::Boolean(false)
        );
    }

    #[test]
    fn field_type_default_string() {
        assert_eq!(
            FieldType::String.default_toml_value(),
            toml::Value::String(String::new())
        );
    }

    #[test]
    fn field_type_default_u8() {
        assert_eq!(FieldType::U8.default_toml_value(), toml::Value::Integer(0));
    }

    #[test]
    fn field_type_default_vec2() {
        let val = FieldType::Vec2.default_toml_value();
        let arr = val.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert!(arr.iter().all(|v| v.as_float() == Some(0.0)));
    }

    #[test]
    fn field_type_default_vec3() {
        let val = FieldType::Vec3.default_toml_value();
        let arr = val.as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert!(arr.iter().all(|v| v.as_float() == Some(0.0)));
    }

    #[test]
    fn field_type_default_vec4() {
        let val = FieldType::Vec4.default_toml_value();
        let arr = val.as_array().unwrap();
        assert_eq!(arr.len(), 4);
        assert!(arr.iter().all(|v| v.as_float() == Some(0.0)));
    }

    #[test]
    fn field_type_default_quat() {
        let val = FieldType::Quat.default_toml_value();
        let arr = val.as_array().unwrap();
        assert_eq!(arr.len(), 4);
        assert_eq!(arr[0].as_float(), Some(0.0));
        assert_eq!(arr[1].as_float(), Some(0.0));
        assert_eq!(arr[2].as_float(), Some(0.0));
        assert_eq!(arr[3].as_float(), Some(1.0));
    }

    #[test]
    fn field_type_default_color() {
        let val = FieldType::Color.default_toml_value();
        let arr = val.as_array().unwrap();
        assert_eq!(arr.len(), 4);
        assert!(arr.iter().all(|v| v.as_float() == Some(1.0)));
    }

    #[test]
    fn field_type_default_enum_with_variants() {
        let val = FieldType::Enum(vec!["A".into(), "B".into()]).default_toml_value();
        assert_eq!(val.as_str(), Some("A"));
    }

    #[test]
    fn field_type_default_enum_empty() {
        let val = FieldType::Enum(vec![]).default_toml_value();
        assert_eq!(val.as_str(), Some(""));
    }

    #[test]
    fn field_type_default_asset_ref() {
        assert_eq!(
            FieldType::AssetRef("Material".into()).default_toml_value(),
            toml::Value::String(String::new())
        );
    }

    #[test]
    fn field_type_default_bvec3() {
        let val = FieldType::BVec3.default_toml_value();
        let arr = val.as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert!(arr.iter().all(|v| v.as_bool() == Some(false)));
    }

    #[test]
    fn field_type_default_u64() {
        assert_eq!(FieldType::U64.default_toml_value(), toml::Value::Integer(0));
    }

    #[test]
    fn deserialize_bvec3_from_json() {
        let json = r#"{"name":"locked","field_type":"BVec3","default_value":null}"#;
        let field: FieldSchema = serde_json::from_str(json).expect("failed to deserialize BVec3");
        assert_eq!(field.field_type, FieldType::BVec3);
    }

    #[test]
    fn deserialize_u64_from_json() {
        let json = r#"{"name":"material_id","field_type":"U64","default_value":null}"#;
        let field: FieldSchema = serde_json::from_str(json).expect("failed to deserialize U64");
        assert_eq!(field.field_type, FieldType::U64);
    }

    #[test]
    fn native_default_without_toml_value_does_not_emit_type_fallback() {
        let json = r#"{
            "name":"Script",
            "base_class":"AcaciaScript",
            "fields":[
                {"name":"Label","field_type":"String","default_value":null,"native_default":true},
                {"name":"Managed","field_type":"String","default_value":null,"native_default":false}
            ]
        }"#;
        let schema: ComponentSchema = serde_json::from_str(json).unwrap();
        let defaults = schema.default_toml_table();
        assert!(!defaults.contains_key("Label"));
        assert_eq!(defaults["Managed"].as_str(), Some(""));
    }

    #[test]
    fn schema_serialize_roundtrip() {
        let schema = ComponentSchema {
            name: "TestComp".into(),
            namespace: None,
            base_class: "Component".into(),
            requires: vec![],
            fields: vec![
                FieldSchema {
                    name: "speed".into(),
                    field_type: FieldType::Float,
                    default_value: Some(toml::Value::Float(5.0)),
                    native_default: false,
                    attributes: vec![],
                },
                FieldSchema {
                    name: "count".into(),
                    field_type: FieldType::Int,
                    default_value: None,
                    native_default: false,
                    attributes: vec![],
                },
            ],
        };

        let json = serde_json::to_string(&schema).unwrap();
        let deserialized: ComponentSchema = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.name, schema.name);
        assert_eq!(deserialized.base_class, schema.base_class);
        assert_eq!(deserialized.fields.len(), schema.fields.len());
        assert_eq!(deserialized.fields[0].field_type, FieldType::Float);
        assert_eq!(deserialized.fields[1].field_type, FieldType::Int);
    }

    #[test]
    fn deserialize_schema_with_attributes() {
        let json = r#"{
            "name": "Enemy",
            "base_class": "Component",
            "fields": [
                {
                    "name": "health",
                    "field_type": "Float",
                    "default_value": 100.0,
                    "attributes": [
                        { "kind": "Range", "min": 0.0, "max": 200.0 },
                        { "kind": "Tooltip", "text": "Maximum health points" }
                    ]
                },
                {
                    "name": "label",
                    "field_type": "String",
                    "default_value": null,
                    "attributes": [
                        { "kind": "Header", "text": "Display" },
                        { "kind": "ReadOnly" }
                    ]
                }
            ]
        }"#;

        let schema: ComponentSchema = serde_json::from_str(json).expect("failed to deserialize");
        assert_eq!(schema.fields[0].attributes.len(), 2);
        assert_eq!(
            schema.fields[0].attributes[0],
            FieldAttribute::Range {
                min: 0.0,
                max: 200.0
            }
        );
        assert_eq!(
            schema.fields[0].attributes[1],
            FieldAttribute::Tooltip {
                text: "Maximum health points".into()
            }
        );
        assert_eq!(schema.fields[1].attributes.len(), 2);
        assert_eq!(
            schema.fields[1].attributes[0],
            FieldAttribute::Header {
                text: "Display".into()
            }
        );
        assert_eq!(schema.fields[1].attributes[1], FieldAttribute::ReadOnly);
    }

    #[test]
    fn deserialize_schema_without_attributes_backward_compat() {
        let json = r#"{
            "name": "Simple",
            "base_class": "Component",
            "fields": [
                { "name": "speed", "field_type": "Float", "default_value": 5.0 }
            ]
        }"#;

        let schema: ComponentSchema = serde_json::from_str(json).expect("failed to deserialize");
        assert_eq!(schema.fields[0].attributes.len(), 0);
    }

    #[test]
    fn attribute_roundtrip_serialization() {
        let attrs = vec![
            FieldAttribute::Range {
                min: -1.0,
                max: 1.0,
            },
            FieldAttribute::Min { value: 0.0 },
            FieldAttribute::Max { value: 100.0 },
            FieldAttribute::Header {
                text: "Section".into(),
            },
            FieldAttribute::Tooltip {
                text: "A tip".into(),
            },
            FieldAttribute::Space { height: 12.0 },
            FieldAttribute::HideInInspector,
            FieldAttribute::ShowIf {
                field: "is_enabled".into(),
            },
            FieldAttribute::ReadOnly,
            FieldAttribute::Delayed,
            FieldAttribute::InspectorName {
                display_name: "HP".into(),
            },
            FieldAttribute::InspectorOrder { order: 5 },
            FieldAttribute::TextArea {
                min_lines: 3,
                max_lines: 10,
            },
            FieldAttribute::ColorUsage {
                show_alpha: true,
                hdr: false,
            },
            FieldAttribute::Group {
                label: "Physics".into(),
            },
            FieldAttribute::EndGroup,
            FieldAttribute::FilePath {
                filter: "*.png,*.jpg".into(),
            },
            FieldAttribute::DirPath,
            FieldAttribute::Flags {
                names: vec!["Fire".into(), "Water".into()],
            },
        ];

        let schema = FieldSchema {
            name: "test".into(),
            field_type: FieldType::Float,
            default_value: None,
            native_default: false,
            attributes: attrs.clone(),
        };

        let json = serde_json::to_string(&schema).unwrap();
        let deserialized: FieldSchema = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.attributes, attrs);
    }
}
