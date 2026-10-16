use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{DescriptorError, DescriptorId, DescriptorKey, DescriptorRef, FieldDescriptor};

#[cfg(feature = "authoring")]
use serde::{Deserialize, Serialize};

#[cfg(feature = "authoring")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComponentCategory {
    Core,
    Rendering,
    Physics,
    Audio,
    Animation,
    Input,
    Ui,
    Scripting,
    Editor,
    Tooling,
    Custom(String),
}

/// The node dimension a component requires to function.
///
/// A node has exactly one dimension kind (general, 2D, or 3D); a general node
/// carries no transform of any kind. A component that needs a position in any of
/// its modes is `Requires2D`/`Requires3D` and may only attach to a node of that
/// dimension; `Any` components function without a transform and may attach to a
/// general node (they may still consume a transform opportunistically when one is
/// present, e.g. `UICanvas` world-space mode).
///
/// The model is dimension-open: a future kind (e.g. 4D) is one new variant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "authoring", serde(rename_all = "camelCase"))]
pub enum ComponentDimension {
    /// Functions on any node; the only dimension a general node accepts.
    #[default]
    Any,
    /// Requires a 2D node (carries `LocalTransform2D`).
    Requires2D,
    /// Requires a 3D node (carries `LocalTransform3D`).
    Requires3D,
}

#[cfg(feature = "authoring")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComponentClassification {
    pub authoring: bool,
    pub runtime_only: bool,
    pub hidden: bool,
    pub serializable: bool,
    pub script_visible: bool,
}

#[cfg(feature = "authoring")]
impl ComponentClassification {
    pub const fn authoring() -> Self {
        Self {
            authoring: true,
            runtime_only: false,
            hidden: false,
            serializable: true,
            script_visible: true,
        }
    }

    pub const fn runtime_only() -> Self {
        Self {
            authoring: false,
            runtime_only: true,
            hidden: true,
            serializable: false,
            script_visible: false,
        }
    }

    pub const fn hidden_serializable() -> Self {
        Self {
            authoring: false,
            runtime_only: false,
            hidden: true,
            serializable: true,
            script_visible: false,
        }
    }
}

#[cfg(feature = "authoring")]
impl Default for ComponentClassification {
    fn default() -> Self {
        Self::authoring()
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "authoring", derive(Serialize, Deserialize))]
#[cfg_attr(
    feature = "authoring",
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct ComponentDescriptor {
    pub id: DescriptorId,
    pub key: DescriptorKey,
    pub name: String,
    #[cfg(feature = "authoring")]
    pub display_name: String,
    #[cfg(feature = "authoring")]
    pub category: ComponentCategory,
    #[cfg(feature = "authoring")]
    pub classification: ComponentClassification,
    /// The node dimension this component requires. Builtin descriptors classify
    /// this explicitly at construction so omitting it is a compile error.
    pub dimension: ComponentDimension,
    #[cfg_attr(
        feature = "authoring",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub required: Vec<DescriptorRef>,
    /// The component groups this component is a member of. A group is a key
    /// with no component of its own (a parent type such as
    /// `acacia.particles3d.ParticleSystem3D`) that any member stands in for:
    /// a reference typed by the group accepts a node carrying any member.
    #[cfg_attr(
        feature = "authoring",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub groups: Vec<DescriptorRef>,
    #[cfg_attr(
        feature = "authoring",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub layout_hash: Option<u64>,
    #[cfg_attr(
        feature = "authoring",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub fields: Vec<FieldDescriptor>,
    /// Whether the component's type declares enablement, so a node can carry
    /// an enabled flag for it. The world's registration of the type is the
    /// source; a descriptor built on its own leaves it false.
    #[cfg_attr(
        feature = "authoring",
        serde(default, skip_serializing_if = "core::ops::Not::not")
    )]
    pub enableable: bool,
}

impl ComponentDescriptor {
    pub fn new(key: DescriptorKey, name: impl Into<String>, dimension: ComponentDimension) -> Self {
        Self {
            id: key.descriptor_id(),
            key,
            name: name.into(),
            #[cfg(feature = "authoring")]
            display_name: String::new(),
            #[cfg(feature = "authoring")]
            category: ComponentCategory::Custom(String::new()),
            #[cfg(feature = "authoring")]
            classification: ComponentClassification::default(),
            dimension,
            required: Vec::new(),
            groups: Vec::new(),
            layout_hash: None,
            fields: Vec::new(),
            enableable: false,
        }
    }

    #[cfg(feature = "authoring")]
    pub fn with_authoring(
        mut self,
        display_name: impl Into<String>,
        category: ComponentCategory,
        classification: ComponentClassification,
    ) -> Self {
        self.display_name = display_name.into();
        self.category = category;
        self.classification = classification;
        self
    }

    /// Make this component a member of the group `group`.
    pub fn in_group(mut self, group: DescriptorKey) -> Self {
        self.groups.push(DescriptorRef::new(group));
        self
    }

    pub fn validate(&self) -> Result<(), DescriptorError> {
        let expected = self.key.descriptor_id();
        if self.id != expected {
            return Err(DescriptorError::IdMismatch {
                key: self.key.clone(),
                expected,
                actual: self.id,
            });
        }

        if self.groups.iter().any(|group| group.key == self.key) {
            return Err(DescriptorError::SelfGroup {
                descriptor: self.key.clone(),
            });
        }

        let mut seen = BTreeSet::new();
        for field in &self.fields {
            if !seen.insert(field.name.as_str()) {
                return Err(DescriptorError::DuplicateField {
                    descriptor: self.key.clone(),
                    field: field.name.clone(),
                });
            }
            field
                .ty
                .validate_reference_contracts(&self.key, &field.name)?;
        }

        Ok(())
    }
}

#[cfg(feature = "authoring")]
#[macro_export]
macro_rules! component_descriptor {
    ($key:expr, $name:expr, $display_name:expr, $category:expr, $classification:expr, $dimension:expr $(,)?) => {
        $crate::ComponentDescriptor::new($key, $name, $dimension).with_authoring(
            $display_name,
            $category,
            $classification,
        )
    };
}

#[cfg(not(feature = "authoring"))]
#[macro_export]
macro_rules! component_descriptor {
    ($key:expr, $name:expr, $display_name:expr, $category:expr, $classification:expr, $dimension:expr $(,)?) => {
        $crate::ComponentDescriptor::new($key, $name, $dimension)
    };
}
