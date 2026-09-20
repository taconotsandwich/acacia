use std::collections::BTreeMap;

use acacia_ui::script::{UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{UiCommandId, UiCommandResultValueData, UiDocumentInstanceId, UiElementId};

#[derive(Clone, Default)]
pub struct Elements {
    document: Option<UiDocumentInstanceId>,
    pending: Vec<(&'static str, UiCommandId)>,
    resolved: BTreeMap<&'static str, UiElementId>,
}

impl Elements {
    pub fn get(&self, name: &str) -> Option<UiElementId> {
        self.resolved.get(name).copied()
    }

    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        let mut found = Vec::new();
        self.pending.retain(|(name, command)| {
            let Some(result) = snapshot.result(*command) else {
                return true;
            };
            if let Ok(UiCommandResultValueData::Element(element)) = result.value.data() {
                self.resolved.insert(name, element);
                found.push(element);
            }
            false
        });
        found
    }

    pub fn mount(&mut self, document: UiDocumentInstanceId, commands: &mut UiPresentationCommands) {
        if self.document == Some(document) {
            return;
        }
        self.document = Some(document);
        self.pending.clear();
        self.resolved.clear();
        for name in [
            "hierarchy",
            "project-name",
            "selected-node",
            "world-surface",
            "world-overlay",
        ] {
            self.pending
                .push((name, commands.find_element(document, name)));
        }
    }
}
