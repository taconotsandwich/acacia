use serde::{Deserialize, Serialize};

use crate::{DescriptorError, DescriptorId, DescriptorKey, DescriptorRef, FieldDescriptor};

// ---------------------------------------------------------------------------
// Component descriptors
// ---------------------------------------------------------------------------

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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComponentDimension {
    /// Functions on any node; the only dimension a general node accepts.
    #[default]
    Any,
    /// Requires a 2D node (carries `LocalTransform2D`).
    Requires2D,
    /// Requires a 3D node (carries `LocalTransform3D`).
    Requires3D,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComponentClassification {
    pub authoring: bool,
    pub runtime_only: bool,
    pub hidden: bool,
    pub serializable: bool,
    pub script_visible: bool,
}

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

impl Default for ComponentClassification {
    fn default() -> Self {
        Self::authoring()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComponentDescriptor {
    pub id: DescriptorId,
    pub key: DescriptorKey,
    pub name: String,
    pub display_name: String,
    pub category: ComponentCategory,
    pub classification: ComponentClassification,
    /// The node dimension this component requires. Builtin descriptors classify
    /// this explicitly at construction so omitting it is a compile error.
    pub dimension: ComponentDimension,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required: Vec<DescriptorRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_hash: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldDescriptor>,
}

impl ComponentDescriptor {
    /// Construct a component descriptor. `dimension` is required: every builtin
    /// descriptor must state the node dimension it works on, so omitting it is a
    /// compile error rather than a silent `Any`. Use `ComponentDimension::Any`
    /// for components that function without a transform.
    pub fn new(
        key: DescriptorKey,
        name: impl Into<String>,
        display_name: impl Into<String>,
        category: ComponentCategory,
        classification: ComponentClassification,
        dimension: ComponentDimension,
    ) -> Self {
        Self {
            id: key.descriptor_id(),
            key,
            name: name.into(),
            display_name: display_name.into(),
            category,
            classification,
            dimension,
            required: Vec::new(),
            layout_hash: None,
            fields: Vec::new(),
        }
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

        let mut seen = std::collections::HashSet::new();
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
