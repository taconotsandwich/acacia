use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::{DescriptorError, DescriptorKey, DescriptorRef, is_canonical_type_name};

#[cfg(feature = "authoring")]
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(rename_all = "camelCase", deny_unknown_fields))]
pub struct FieldDescriptor {
    pub name: String,
    #[cfg(feature = "authoring")]
    pub display_name: String,
    pub ty: FieldType,
    #[cfg(feature = "authoring")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<DescriptorValue>,
    #[cfg(feature = "authoring")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<FieldAttribute>,
    /// Keys this field was stored under before, from `[FormerlyNamed]`. Authored data
    /// stored under one of them reads into this field and is saved under `name`.
    #[cfg(feature = "authoring")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_names: Vec<String>,
    pub visibility: FieldVisibility,
}

impl FieldDescriptor {
    pub fn new(name: impl Into<String>, ty: FieldType) -> Self {
        Self {
            name: name.into(),
            ty,
            #[cfg(feature = "authoring")]
            display_name: String::new(),
            #[cfg(feature = "authoring")]
            default_value: None,
            #[cfg(feature = "authoring")]
            attributes: Vec::new(),
            #[cfg(feature = "authoring")]
            former_names: Vec::new(),
            visibility: FieldVisibility::default(),
        }
    }

    #[cfg(feature = "authoring")]
    pub fn with_display_name(mut self, display_name: impl Into<String>) -> Self {
        self.display_name = display_name.into();
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(
    feature = "authoring",
    serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)
)]
pub enum FieldType {
    Bool,
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    String,
    Vec2,
    Vec3,
    Vec4,
    Quat,
    Color,
    Enum {
        #[cfg(feature = "authoring")]
        variants: Vec<String>,
        /// What a field holds for each of `variants`, for an enum stored as its
        /// value. Empty when a field holds the variant's name.
        #[cfg(feature = "authoring")]
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        values: Vec<DescriptorValue>,
    },
    AssetRef {
        asset_type: Option<DescriptorRef>,
    },
    EntityRef,
    ComponentRef {
        component_type: DescriptorRef,
    },
    Reference {
        contract: ReferenceContract,
    },
    Table {
        fields: Vec<FieldDescriptor>,
    },
    Array {
        element: Box<FieldType>,
    },
    Bytes,
    Custom {
        descriptor: DescriptorRef,
    },
}

impl FieldType {
    pub fn contains_reference(&self) -> bool {
        match self {
            Self::Reference { .. } => true,
            Self::Table { fields } => fields.iter().any(|field| field.ty.contains_reference()),
            Self::Array { element } => element.contains_reference(),
            _ => false,
        }
    }

    pub(crate) fn validate_reference_contracts(
        &self,
        descriptor: &DescriptorKey,
        field_path: &str,
    ) -> Result<(), DescriptorError> {
        match self {
            Self::Reference { contract } => {
                contract
                    .validate()
                    .map_err(|reason| DescriptorError::InvalidReferenceContract {
                        descriptor: descriptor.clone(),
                        field: field_path.to_string(),
                        reason,
                    })
            }
            Self::Table { fields } => {
                for field in fields {
                    let nested_path = format!("{field_path}.{}", field.name);
                    field.ty.validate_reference_contracts(descriptor, &nested_path)?;
                }
                Ok(())
            }
            Self::Array { element } => element.validate_reference_contracts(descriptor, &format!("{field_path}[]")),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(deny_unknown_fields))]
pub struct ReferenceContract {
    pub declared_type: String,
    pub implementers: Vec<ReferenceImplementer>,
}

impl ReferenceContract {
    fn validate(&self) -> Result<(), String> {
        if !is_canonical_type_name(&self.declared_type) {
            return Err(format!(
                "declared_type '{}' is not a canonical type name",
                self.declared_type
            ));
        }

        let mut previous: Option<&ReferenceImplementer> = None;
        for implementer in &self.implementers {
            if !is_canonical_type_name(&implementer.full_name) {
                return Err(format!(
                    "implementer full_name '{}' is not a canonical type name",
                    implementer.full_name
                ));
            }
            let expected_type_id = xxhash_rust::xxh64::xxh64(implementer.full_name.as_bytes(), 0);
            if implementer.type_id != expected_type_id {
                return Err(format!(
                    "implementer '{}' has type_id {}, expected canonical xxHash64 {}",
                    implementer.full_name, implementer.type_id, expected_type_id
                ));
            }
            if let Some(previous) = previous
                && dotnet_ordinal_compare(&previous.full_name, &implementer.full_name) != Ordering::Less
            {
                return Err(format!(
                    "implementers must be strictly ordered by full_name; '{}' follows '{}'",
                    implementer.full_name, previous.full_name
                ));
            }
            previous = Some(implementer);
        }

        let mut type_ids = BTreeSet::new();
        for implementer in &self.implementers {
            if !type_ids.insert(implementer.type_id) {
                return Err(format!(
                    "implementer type_id {} appears more than once",
                    implementer.type_id
                ));
            }
        }

        Ok(())
    }
}

pub(crate) fn dotnet_ordinal_compare(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(deny_unknown_fields))]
pub struct ReferenceImplementer {
    pub full_name: String,
    pub type_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(rename_all = "camelCase", deny_unknown_fields))]
pub struct FieldVisibility {
    pub serializable: bool,
    #[cfg(feature = "authoring")]
    pub editor_visible: bool,
    #[cfg(feature = "authoring")]
    pub script_visible: bool,
}

impl FieldVisibility {
    pub const fn hidden_runtime() -> Self {
        Self {
            serializable: false,
            #[cfg(feature = "authoring")]
            editor_visible: false,
            #[cfg(feature = "authoring")]
            script_visible: false,
        }
    }
}

impl Default for FieldVisibility {
    fn default() -> Self {
        Self {
            serializable: true,
            #[cfg(feature = "authoring")]
            editor_visible: true,
            #[cfg(feature = "authoring")]
            script_visible: true,
        }
    }
}

#[cfg(feature = "authoring")]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DescriptorValue(pub serde_json::Value);

#[cfg(feature = "authoring")]
impl DescriptorValue {
    pub fn new(value: impl Into<serde_json::Value>) -> Self {
        Self(value.into())
    }
}

#[cfg(feature = "authoring")]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FieldAttribute {
    pub name: String,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub arguments: serde_json::Value,
}

#[cfg(feature = "authoring")]
impl FieldAttribute {
    pub fn marker(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            arguments: serde_json::Value::Null,
        }
    }

    pub fn tooltip(text: impl Into<String>) -> Self {
        Self {
            name: "Tooltip".into(),
            arguments: serde_json::json!({ "text": text.into() }),
        }
    }
}

#[cfg(feature = "authoring")]
#[macro_export]
macro_rules! field_descriptor {
    ($name:expr, $display_name:expr, $ty:expr $(,)?) => {
        $crate::FieldDescriptor::new($name, $ty).with_display_name($display_name)
    };
}

#[cfg(feature = "authoring")]
#[macro_export]
macro_rules! enum_field_type {
    ($variants:expr $(,)?) => {
        $crate::FieldType::Enum {
            variants: $variants,
            values: ::core::default::Default::default(),
        }
    };
}

#[cfg(not(feature = "authoring"))]
#[macro_export]
macro_rules! enum_field_type {
    ($variants:expr $(,)?) => {
        $crate::FieldType::Enum {}
    };
}

#[cfg(not(feature = "authoring"))]
#[macro_export]
macro_rules! field_descriptor {
    ($name:expr, $display_name:expr, $ty:expr $(,)?) => {
        $crate::FieldDescriptor::new($name, $ty)
    };
}
