use std::collections::HashSet;

use acacia_api_desc::DescriptorId;

use super::inspector::{InspectorField, InspectorSection, SectionKind, is_transform_group};
use super::{EditorState, Node, SelectionState};

/// Placeholder shown by multi-selection Inspector fields whose selected targets
/// hold differing effective values.
pub(crate) const MIXED_FIELD_VALUE: &str = "-";

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
enum SectionIdentity {
    Intrinsic,
    Transform(String),
    ComponentId(DescriptorId),
    ComponentName(String),
    ScriptId(DescriptorId),
    ScriptName(String),
}

impl EditorState {
    /// World nodes currently shown by the Inspector: all selected nodes
    /// (primary first) when unlocked with a multi-selection, the single target
    /// node otherwise, or empty when targeting project settings, an asset or
    /// nothing.
    pub(crate) fn inspected_nodes(&self) -> Vec<&Node> {
        if self.project_settings_target {
            return Vec::new();
        }
        self.inspected_target_nodes(&self.inspector_target())
    }

    /// World nodes currently inspected by the Inspector: all selected nodes
    /// (primary first) when unlocked with a multi-selection, or the single
    /// target node otherwise.
    pub(super) fn inspected_target_nodes<'a>(&'a self, target: &SelectionState) -> Vec<&'a Node> {
        if target.node_id.is_empty() {
            return Vec::new();
        }
        if !self.inspector_locked() && self.selected_node_ids.len() > 1 {
            let mut seen = HashSet::new();
            let mut nodes = Vec::with_capacity(self.selected_node_ids.len());
            for id in std::iter::once(&target.node_id).chain(self.selected_node_ids.iter()) {
                if seen.insert(id.as_str())
                    && let Some(node) = self.expanded_nodes.iter().find(|node| node.id == *id)
                {
                    nodes.push(&**node);
                }
            }
            return nodes;
        }
        self.expanded_nodes
            .iter()
            .find(|node| node.id == target.node_id)
            .map(|node| &**node)
            .into_iter()
            .collect()
    }

    /// Build shared Inspector sections across several selected world nodes.
    /// Sections are intersected by descriptor identity (or transform kind /
    /// component name when undescribed), and differing field values collapse to
    /// [`MIXED_FIELD_VALUE`].
    pub(super) fn multi_node_inspector_sections(&self, nodes: &[&Node]) -> Vec<InspectorSection> {
        let per_node: Vec<Vec<InspectorSection>> =
            nodes.iter().map(|node| self.node_inspector_sections(node)).collect();
        let Some((first, rest)) = per_node.split_first() else {
            return Vec::new();
        };

        let mut shared = Vec::new();
        let mut seen = HashSet::new();
        for section in first {
            let identity = self.section_identity(section);
            if !seen.insert(identity.clone()) {
                continue;
            }
            let mut matched = Vec::with_capacity(nodes.len());
            matched.push(section);
            let mut all_present = true;
            for sections in rest {
                if let Some(other) = sections
                    .iter()
                    .find(|candidate| self.section_identity(candidate) == identity)
                {
                    matched.push(other);
                } else {
                    all_present = false;
                    break;
                }
            }
            if all_present {
                shared.push(merge_sections(&matched));
            }
        }
        shared
    }

    fn section_identity(&self, section: &InspectorSection) -> SectionIdentity {
        match section.kind {
            SectionKind::Intrinsic => SectionIdentity::Intrinsic,
            SectionKind::Transform => SectionIdentity::Transform(section.title.clone()),
            SectionKind::Component => match self.find_component_descriptor(&section.component) {
                Some(descriptor) => SectionIdentity::ComponentId(descriptor.id),
                None => SectionIdentity::ComponentName(section.component.clone()),
            },
            SectionKind::Script => match self.find_script_behavior(&section.component) {
                Some(behavior) => SectionIdentity::ScriptId(behavior.descriptor.id),
                None => SectionIdentity::ScriptName(section.component.clone()),
            },
        }
    }
}

fn merge_sections(sections: &[&InspectorSection]) -> InspectorSection {
    let first = sections[0];
    let mut merged = first.clone();
    merged.enabled = sections.iter().all(|section| section.enabled);
    merged.enableable = sections.iter().all(|section| section.enableable);
    merged.is_removable = sections.iter().all(|section| section.is_removable);
    merged.is_modified = false;
    merged.fields = merge_fields(sections);
    merged
}

fn merge_fields(sections: &[&InspectorSection]) -> Vec<InspectorField> {
    let first = &sections[0].fields;
    let rest = &sections[1..];
    let mut mixed_arrays = HashSet::new();
    let mut merged_fields = Vec::with_capacity(first.len());

    for field in first {
        if field.array_index >= 0 {
            let array_path = array_path_prefix(&field.field_key);
            if mixed_arrays.contains(array_path) {
                continue;
            }
        }
        let mut matched = Vec::with_capacity(sections.len());
        matched.push(field);
        let mut all_present = true;
        for section in rest {
            if let Some(other) = section.fields.iter().find(|candidate| fields_match(field, candidate)) {
                matched.push(other);
            } else {
                all_present = false;
                break;
            }
        }
        if !all_present {
            continue;
        }
        if field.editor_kind == "array-header" {
            let same_count = matched[1..].iter().all(|other| other.value == field.value);
            let mut header = field.clone();
            header.is_overridden = false;
            header.revert_value = None;
            if same_count {
                header.editable = matched.iter().all(|other| other.editable);
            } else {
                mixed_arrays.insert(field.field_key.clone());
                header.value = MIXED_FIELD_VALUE.to_string();
                header.raw_value.clear();
                header.editable = false;
            }
            merged_fields.push(header);
            continue;
        }
        merged_fields.push(merge_single_field(&matched));
    }

    merged_fields
}

fn fields_match(first: &InspectorField, other: &InspectorField) -> bool {
    if !first.field_key.is_empty() {
        first.field_key == other.field_key && first.editor_kind == other.editor_kind
    } else {
        first.name == other.name && first.group == other.group && first.editor_kind == other.editor_kind
    }
}

fn merge_single_field(fields: &[&InspectorField]) -> InspectorField {
    let first = fields[0];
    let mut merged = first.clone();
    merged.editable = fields.iter().all(|field| field.editable);
    merged.is_overridden = false;
    merged.revert_value = None;

    if is_multi_channel_field(first) {
        let split: Vec<Vec<&str>> = fields.iter().map(|field| split_channels(&field.value)).collect();
        let count = split[0].len();
        if count >= 2 && split.iter().all(|parts| parts.len() == count) {
            let channels: Vec<&str> = (0..count)
                .map(|index| {
                    let expected = split[0][index];
                    if split[1..].iter().all(|parts| parts[index] == expected) {
                        expected
                    } else {
                        MIXED_FIELD_VALUE
                    }
                })
                .collect();
            merged.value = channels.join(", ");
            merged.raw_value.clear();
            return merged;
        }
    }

    let same = fields[1..].iter().all(|other| fields_have_same_value(first, other));
    if !same {
        merged.value = MIXED_FIELD_VALUE.to_string();
        merged.raw_value.clear();
    }
    merged
}

fn fields_have_same_value(first: &InspectorField, other: &InspectorField) -> bool {
    if !first.raw_value.is_empty() || !other.raw_value.is_empty() {
        first.raw_value == other.raw_value && first.value == other.value
    } else {
        first.value == other.value
    }
}

fn is_multi_channel_field(field: &InspectorField) -> bool {
    matches!(
        field.editor_kind.as_str(),
        "vec2" | "vec3" | "euler" | "vec4" | "quat" | "color" | "rgba"
    ) || (field.editor_kind == "text"
        && is_transform_group(&field.group)
        && matches!(field.field_key.as_str(), "position" | "scale")
        && split_channels(&field.value).len() >= 2)
}

fn split_channels(value: &str) -> Vec<&str> {
    value
        .split([',', ' '])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

fn array_path_prefix(field_key: &str) -> &str {
    field_key.split_once('[').map_or(field_key, |(prefix, _)| prefix)
}
