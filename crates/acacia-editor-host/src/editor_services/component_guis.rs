use std::rc::Rc;

use acacia_editor::session::{ComponentEditorGui, ComponentEditorSection};
use acacia_editor::state::ConsoleEntry;

use super::EditorServices;
use crate::managed_editor::{self, ExtensionProvider};

impl EditorServices {
    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn extension_component_gui_provider(
        &self,
        id: &str,
    ) -> Result<managed_editor::ExtensionProvider, String> {
        let section = self
            .session
            .borrow()
            .component_editor_guis()
            .iter()
            .find(|gui| gui.section.id() == id)
            .map(|gui| gui.section.clone())
            .ok_or_else(|| format!("Inspector GUI '{id}' is not shown"))?;
        self.component_section_provider(&section)
    }

    fn component_section_provider(
        &self,
        section: &ComponentEditorSection,
    ) -> Result<ExtensionProvider, String> {
        let invocations = self.extension_invocations.borrow();
        match &section.field {
            Some(field) => invocations.field_drawer(&field.attribute),
            None => invocations.component_editor(&section.component_type),
        }
    }

    /// Whether the component editors built GUIs for exactly the sections the
    /// Inspector shows, so that [`Self::sync_component_editor_guis`] would do
    /// nothing.
    pub(crate) fn component_editor_guis_settled(&self) -> bool {
        let session = self.session.borrow();
        session
            .component_editor_guis()
            .iter()
            .map(|gui| &gui.section)
            .eq(session.component_editor_sections().iter())
    }

    /// Have the component editors build GUIs for the sections the Inspector
    /// shows and drop those of the sections that went. A new section runs
    /// its editor's `CreateInspectorGUI`, which may change the session. A
    /// section whose editor code cannot be reached shows its default rows.
    pub fn sync_component_editor_guis(self: &Rc<Self>) {
        let sections = self.session.borrow().component_editor_sections();
        let mut layouts = std::collections::BTreeMap::new();
        // Each provider shows the sections it owns, the managed session first.
        let mut providers = vec![];
        if self.extension_invocations.borrow().uses_coreclr() {
            providers.push(ExtensionProvider::CoreClr);
        }
        providers.extend(self.rust_providers());
        for provider in providers {
            let wanted: Vec<_> = sections
                .iter()
                .filter(|section| self.component_section_provider(section) == Ok(provider))
                .cloned()
                .collect();
            let _scope = self.extension_scope();
            let result = match provider {
                ExtensionProvider::CoreClr => {
                    managed_editor::show_component_editor_sections(&wanted)
                        .map_err(|error| error.to_string())
                }
                provider => (|| {
                    let request = managed_editor::section_request_json(&wanted)
                        .map_err(|error| error.to_string())?;
                    let value = self.call_rust_editor(
                        provider,
                        "inspectorShow",
                        serde_json::from_str(&request).map_err(|error| error.to_string())?,
                    )?;
                    managed_editor::section_guis(
                        &wanted,
                        serde_json::from_value(value).map_err(|error| error.to_string())?,
                    )
                })(),
            };
            let guis = result.unwrap_or_else(|error| {
                self.session
                    .borrow_mut()
                    .push_console_entry(ConsoleEntry::error(
                        format!(
                            "The component editors could not show their inspector GUIs: {error}"
                        ),
                        "component editors",
                    ));
                wanted
                    .into_iter()
                    .map(ComponentEditorGui::default_rows)
                    .collect()
            });
            for gui in guis {
                layouts.insert(gui.section.id(), gui);
            }
            if provider != ExtensionProvider::CoreClr {
                self.report_rust_result(self.call_rust_editor(
                    provider,
                    "inspectorFailures",
                    serde_json::Value::Null,
                ));
            }
        }
        let guis = sections
            .into_iter()
            .map(|section| {
                layouts
                    .remove(&section.id())
                    .unwrap_or_else(|| ComponentEditorGui::default_rows(section))
            })
            .collect();
        self.session.borrow_mut().set_component_editor_guis(guis);
    }
}
