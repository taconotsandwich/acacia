use acacia_api_desc::FieldDescriptor;
use acacia_node::NodeDimension;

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
    /// The script's required node dimension from the strict v1 behavior manifest.
    pub dimension: ScriptDimension,
    /// The script's authored serialized fields, in declaration order, harvested
    /// from `descriptor_manifest.json` (the same `FieldDescriptor` model that
    /// drives component and data-asset rows). Each entry carries the field's
    /// type, display name, default value, and visibility, so the inspector
    /// renders typed editable rows and attach can seed defaults. Empty when the
    /// script has no serialized fields, or when the descriptor manifest is
    /// absent (a never-built project) — the inspector then shows the script
    /// header alone.
    pub fields: Vec<FieldDescriptor>,
}

impl ScriptBehaviorEntry {
    /// Resolve where this script may attach from its manifest dimension.
    pub fn attach_rule(&self) -> ScriptAttachRule {
        match self.dimension {
            ScriptDimension::General => ScriptAttachRule::Anywhere,
            ScriptDimension::D2 => ScriptAttachRule::Requires2D,
            ScriptDimension::D3 => ScriptAttachRule::Requires3D,
        }
    }

    /// The serialized fields the inspector should render rows for: every field
    /// the editor is allowed to show. Hidden (`[HideInInspector]`) fields are
    /// excluded, matching how component descriptors filter their rows.
    pub fn editor_visible_fields(&self) -> impl Iterator<Item = &FieldDescriptor> {
        self.fields
            .iter()
            .filter(|field| field.visibility.editor_visible)
    }
}
