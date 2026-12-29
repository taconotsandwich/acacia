//! The inspector GUI of a `ComponentEditor` or a `FieldDrawer`. While the
//! Inspector shows one node, or several nodes for an editor or drawer that
//! opts in to multi-edit, each shared component or script whose type has an
//! editor is a section the editor builds a GUI for: a document shown in place
//! of the section's default rows, with those rows before or after it, or the
//! rows alone. Each field of its components and scripts that carries an
//! attribute a drawer draws is a section too, whose GUI shows in place of the
//! field's row. The host has the editors and drawers build them as sections
//! come and go, outside the session, since editor code calls back into it.

use acacia_api_desc::FieldDescriptor;

use super::EditorSession;
use super::component_editors::ComponentEditorDomain;
use crate::state::{DISABLED_COMPONENT_KEY, field_label, inspector_attribute_keys, ordered};

/// A section of the Inspector for a component type with an editor, or for
/// one field of it drawn by a field drawer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentEditorSection {
    /// The primary node the Inspector shows.
    pub node_id: String,
    /// Every node the Inspector shows, in selection order: `node_id` first.
    pub node_ids: Vec<String>,
    /// The component's descriptor key.
    pub component_type: String,
    /// The field a drawer draws, or `None` for the component editor's
    /// section.
    pub field: Option<DrawnField>,
}

/// A field of a component that a `FieldDrawer` draws.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DrawnField {
    /// The field's path in the component, a top-level field name.
    pub path: String,
    /// The label its default row shows.
    pub label: String,
    /// The descriptor key of the attribute the drawer draws.
    pub attribute: String,
    /// That attribute's arguments, as the field's descriptor carries them.
    pub arguments: serde_json::Value,
}

const COMPONENT_EDITOR_ID_PREFIX: &str = "component-editor:";
const FIELD_DRAWER_ID_PREFIX: &str = "field-drawer:";

impl ComponentEditorSection {
    /// What names the section's GUI to the editor code and the frontend.
    pub fn id(&self) -> String {
        match &self.field {
            None => format!("{COMPONENT_EDITOR_ID_PREFIX}{}|{}", self.node_id, self.component_type),
            Some(field) => format!(
                "{FIELD_DRAWER_ID_PREFIX}{}|{}|{}",
                self.node_id, self.component_type, field.path
            ),
        }
    }

    /// Whether `id` names a component editor or field drawer section.
    pub fn is_section_id(id: &str) -> bool {
        id.starts_with(COMPONENT_EDITOR_ID_PREFIX) || id.starts_with(FIELD_DRAWER_ID_PREFIX)
    }
}

/// Where a component editor's GUI puts its section's default rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DefaultFields {
    BeforeDocument,
    AfterDocument,
}

/// The GUI a component editor built for its section.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentEditorGui {
    pub section: ComponentEditorSection,
    /// The project-relative document it shows, or `None` for the default
    /// rows alone.
    pub document: Option<String>,
    /// Where it put the default rows, or `None` when it left them out.
    pub default_fields: Option<DefaultFields>,
    /// Which build of the GUI this is: a new build shows on a new canvas.
    pub instance: u64,
}

impl ComponentEditorGui {
    /// The default rows alone, as a section without an editor shows them.
    pub fn default_rows(section: ComponentEditorSection) -> Self {
        Self {
            section,
            document: None,
            default_fields: Some(DefaultFields::AfterDocument),
            instance: 0,
        }
    }
}

impl EditorSession {
    /// The sections the Inspector shows for component and script types with an
    /// editor, and for the fields of its components and scripts that a field
    /// drawer draws, by descriptor key and then field path. Under
    /// multi-selection, only shared components and scripts whose editor or
    /// field drawer opted in to multi-edit produce sections; an asset or empty
    /// selection produces none.
    pub fn component_editor_sections(&self) -> Vec<ComponentEditorSection> {
        let editors = self.extensions.component_editors();
        let state = &self.workspace.state;
        let nodes = state.inspected_nodes();
        let Some((primary, rest)) = nodes.split_first() else {
            return Vec::new();
        };
        let multi = !rest.is_empty();
        let node_ids: Vec<String> = nodes.iter().map(|node| node.id.clone()).collect();
        let mut sections = Vec::new();
        for component in primary.components.keys() {
            if component == DISABLED_COMPONENT_KEY {
                continue;
            }
            let Some(descriptor) = state.find_component_descriptor(component) else {
                continue;
            };
            let shared = rest.iter().all(|other| {
                other.components.keys().any(|other_component| {
                    state
                        .find_component_descriptor(other_component)
                        .is_some_and(|candidate| candidate.id == descriptor.id)
                })
            });
            if !shared {
                continue;
            }
            collect_descriptor_sections(
                editors,
                &primary.id,
                &node_ids,
                multi,
                descriptor.key.as_str().to_owned(),
                descriptor.fields.iter().filter(|field| field.visibility.editor_visible),
                &mut sections,
            );
        }
        for script in primary.scripts.keys() {
            let Some(behavior) = state.find_script_behavior(script) else {
                continue;
            };
            let shared = rest.iter().all(|other| {
                other.scripts.keys().any(|other_script| {
                    state
                        .find_script_behavior(other_script)
                        .is_some_and(|candidate| candidate.descriptor.id == behavior.descriptor.id)
                })
            });
            if !shared {
                continue;
            }
            collect_descriptor_sections(
                editors,
                &primary.id,
                &node_ids,
                multi,
                behavior.descriptor.key.as_str().to_owned(),
                behavior.editor_visible_fields(),
                &mut sections,
            );
        }
        fn order(section: &ComponentEditorSection) -> (&str, Option<&str>) {
            let path = section.field.as_ref().map(|field| field.path.as_str());
            (&section.component_type, path)
        }
        sections.sort_by(|a, b| order(a).cmp(&order(b)));
        sections
    }

    /// The GUIs the editors built for the sections they were last asked
    /// for.
    pub fn component_editor_guis(&self) -> &[ComponentEditorGui] {
        self.extensions.component_editors().guis()
    }

    /// Keep the GUIs the editors built for the current sections.
    pub fn set_component_editor_guis(&mut self, guis: Vec<ComponentEditorGui>) {
        self.extensions.component_editors_mut().set_guis(guis);
    }
}

fn collect_descriptor_sections<'a>(
    editors: &ComponentEditorDomain,
    primary_id: &str,
    node_ids: &[String],
    multi: bool,
    component_type: String,
    fields: impl Iterator<Item = &'a FieldDescriptor>,
    sections: &mut Vec<ComponentEditorSection>,
) {
    let section = |field| ComponentEditorSection {
        node_id: primary_id.to_owned(),
        node_ids: node_ids.to_vec(),
        component_type: component_type.clone(),
        field,
    };
    if editors.has_editor(&component_type) {
        // The default rows of an editor that has not opted in stay
        // read-only under multi-selection, its drawn fields among them.
        if multi && !editors.editor_supports_multi_edit(&component_type) {
            return;
        }
        sections.push(section(None));
    }
    for field in ordered(fields) {
        let Some(attribute) = inspector_attribute_keys(field).find(|attribute| editors.has_field_drawer(attribute))
        else {
            continue;
        };
        if multi && !editors.field_drawer_supports_multi_edit(attribute) {
            continue;
        }
        let arguments = field
            .attributes
            .iter()
            .find(|candidate| candidate.name == attribute)
            .map(|candidate| candidate.arguments.clone())
            .unwrap_or_default();
        sections.push(section(Some(DrawnField {
            path: field.name.clone(),
            label: field_label(field).to_string(),
            attribute: attribute.to_string(),
            arguments,
        })));
    }
}

#[cfg(test)]
#[path = "../tests/session/component_editor_guis.rs"]
mod tests;
