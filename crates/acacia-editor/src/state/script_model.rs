use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorError, DescriptorKey, FieldDescriptor,
};
use acacia_node::NodeDimension;

/// The descriptor key prefix the C# source generator stamps on every script
/// descriptor (`script://GameAssembly/<FullyQualifiedName>`).
pub(crate) const MANAGED_SCRIPT_KEY_PREFIX: &str = "script://GameAssembly/";

/// Whether a script with `rule` may attach to a node of `node_dim`. Mirrors
/// [`crate::state::component_attaches_to`] for scripts: a `general` script (`Anywhere`)
/// attaches to any node, and a dimensional script needs a matching node.
pub fn script_attaches_to(rule: ScriptAttachRule, node_dim: NodeDimension) -> bool {
    match rule {
        ScriptAttachRule::Anywhere => true,
        ScriptAttachRule::Requires2D => node_dim == NodeDimension::D2,
        ScriptAttachRule::Requires3D => node_dim == NodeDimension::D3,
    }
}

/// Merge the managed (C#) and native (Rust) halves into the one attach list the
/// editor renders, sorted by full name and de-duplicated.
///
/// Rust names (`crate::Type`) and C# names (`Ns.Type`) occupy disjoint spaces, so
/// no genuine collision occurs; the dedup only guards a malformed double entry. A
/// project with no Rust scripts keeps the managed list verbatim - it arrives
/// already ordered from its own loader.
pub(crate) fn merged_script_behaviors(
    managed: &[ScriptBehaviorEntry],
    native: &[ScriptBehaviorEntry],
) -> Vec<ScriptBehaviorEntry> {
    if native.is_empty() {
        return managed.to_vec();
    }
    let mut merged = Vec::with_capacity(managed.len() + native.len());
    merged.extend_from_slice(managed);
    merged.extend_from_slice(native);
    merged.sort_by(|a, b| {
        a.full_name
            .cmp(&b.full_name)
            .then_with(|| a.type_id.cmp(&b.type_id))
    });
    merged.dedup_by(|a, b| a.full_name == b.full_name);
    merged
}

/// The node dimension a script requires, derived by the source generator from
/// the script's C# base class: `AcaciaScript` is general (binds no transform),
/// `AcaciaScript2D`/`AcaciaScript3D` require a node of the matching dimension.
///
/// Carried in the behaviour manifest as the lowercase wire key
/// `"general"`/`"2d"`/`"3d"`. The inverse is [`ScriptDimension::as_wire_key`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptDimension {
    /// `AcaciaScript`: binds no transform, attaches to any node.
    General,
    /// `AcaciaScript2D`: requires a 2D node.
    D2,
    /// `AcaciaScript3D`: requires a 3D node.
    D3,
}

impl ScriptDimension {
    /// Parse a dimension from its behaviour-manifest wire key, or `None` for any
    /// unrecognized string. The inverse of [`ScriptDimension::as_wire_key`].
    pub fn from_wire_key(key: &str) -> Option<Self> {
        match key {
            "general" => Some(Self::General),
            "2d" => Some(Self::D2),
            "3d" => Some(Self::D3),
            _ => None,
        }
    }

    /// The lowercase wire key for this dimension (`"general"`/`"2d"`/`"3d"`).
    pub fn as_wire_key(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::D2 => "2d",
            Self::D3 => "3d",
        }
    }

    /// The component dimension a script of this dimension requires.
    pub fn component_dimension(self) -> ComponentDimension {
        match self {
            Self::General => ComponentDimension::Any,
            Self::D2 => ComponentDimension::Requires2D,
            Self::D3 => ComponentDimension::Requires3D,
        }
    }
}

/// Where a script may be attached, the editor-facing resolution of a script's
/// required dimension. Computed by [`ScriptBehaviorEntry::attach_rule`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptAttachRule {
    /// `general` script: attaches to any node (general, 2D, or 3D).
    Anywhere,
    /// `2d` script: attaches only to a 2D node.
    Requires2D,
    /// `3d` script: attaches only to a 3D node.
    Requires3D,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptBehaviorEntry {
    pub full_name: String,
    pub simple_name: String,
    pub type_id: u64,
    pub callback_mask: u16,
    /// The script's component descriptor, the same model a native component
    /// carries: display name, category, classification, required node
    /// dimension, and the authored serialized fields in declaration order.
    /// A C# script's comes from `descriptor_manifest.json`, a Rust script's
    /// from the native behaviour manifest. The inspector renders typed rows
    /// from its fields and attach seeds their defaults.
    pub descriptor: ComponentDescriptor,
    /// The script's former full names, which scenes may still store it under.
    pub former_names: Vec<String>,
}

impl ScriptBehaviorEntry {
    /// A compiled C# script the descriptor manifest says nothing about (the
    /// manifest is absent, as in a project built before it existed). It gets
    /// the descriptor the source generator writes for a script with no class
    /// attributes and no serialized fields, so the inspector shows its header
    /// alone.
    pub fn managed(
        full_name: impl Into<String>,
        simple_name: impl Into<String>,
        type_id: u64,
        callback_mask: u16,
        dimension: ScriptDimension,
    ) -> Result<Self, DescriptorError> {
        let full_name = full_name.into();
        let simple_name = simple_name.into();
        let key = DescriptorKey::new(format!("{MANAGED_SCRIPT_KEY_PREFIX}{full_name}"))?;
        let descriptor =
            ComponentDescriptor::new(key, simple_name.as_str(), dimension.component_dimension())
                .with_authoring(
                    simple_name.as_str(),
                    ComponentCategory::Scripting,
                    ComponentClassification::authoring(),
                )
                .with_icon(acacia_api_desc::EditorIcons::SCRIPT);
        Ok(Self {
            full_name,
            simple_name,
            type_id,
            callback_mask,
            descriptor,
            former_names: Vec::new(),
        })
    }

    /// Whether a scene storing a script under `name` means this script: its
    /// current full name or one of its former names.
    pub fn is_named(&self, name: &str) -> bool {
        self.full_name == name || self.former_names.iter().any(|former| former == name)
    }

    /// Resolve where this script may attach from its descriptor's dimension.
    pub fn attach_rule(&self) -> ScriptAttachRule {
        match self.descriptor.dimension {
            ComponentDimension::Any => ScriptAttachRule::Anywhere,
            ComponentDimension::Requires2D => ScriptAttachRule::Requires2D,
            ComponentDimension::Requires3D => ScriptAttachRule::Requires3D,
        }
    }

    /// The serialized fields the inspector should render rows for: every field
    /// the editor is allowed to show. Hidden (`[HideInInspector]`) fields are
    /// excluded, matching how component descriptors filter their rows.
    pub fn editor_visible_fields(&self) -> impl Iterator<Item = &FieldDescriptor> {
        self.descriptor
            .fields
            .iter()
            .filter(|field| field.visibility.editor_visible)
    }
}
