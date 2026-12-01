use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension, DescriptorError,
    DescriptorKey, FieldDescriptor,
};
use acacia_node::NodeDimension;

/// The descriptor key prefix the C# source generator stamps on every script
/// descriptor (`script://GameAssembly/<FullyQualifiedName>`).
pub(crate) const MANAGED_SCRIPT_KEY_PREFIX: &str = "script://GameAssembly/";

fn component_dimension_for_node(dimension: NodeDimension) -> ComponentDimension {
    match dimension {
        NodeDimension::General => ComponentDimension::Any,
        NodeDimension::D2 => ComponentDimension::Requires2D,
        NodeDimension::D3 => ComponentDimension::Requires3D,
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
    merged.sort_by(|a, b| a.full_name.cmp(&b.full_name).then_with(|| a.type_id.cmp(&b.type_id)));
    merged.dedup_by(|a, b| a.full_name == b.full_name);
    merged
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
        dimension: NodeDimension,
    ) -> Result<Self, DescriptorError> {
        let full_name = full_name.into();
        let simple_name = simple_name.into();
        let key = DescriptorKey::new(format!("{MANAGED_SCRIPT_KEY_PREFIX}{full_name}"))?;
        let descriptor = ComponentDescriptor::new(key, simple_name.as_str(), component_dimension_for_node(dimension))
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
