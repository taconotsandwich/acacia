//! Immutable popup subgraph for an authored select's options.

use super::*;
use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UiSelectionMode};

impl DocumentBuilder<'_> {
    pub(super) fn compile_select(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        select: CompiledNodeId,
        range: UiSourceRange,
        attributes: &mut CompiledAttributes,
    ) -> CompiledNodeId {
        let value = |name: &str| {
            attributes.attributes.iter().find_map(|attribute| {
                (self.strings.get(attribute.name) == Some(name))
                    .then(|| self.strings.get(attribute.value))
                    .flatten()
            })
        };
        let mode = UiSelectionMode::for_element("select", value(SELECTION_MODE_ATTRIBUTE), value("multiple"));
        let mode_name = self.strings.intern(SELECTION_MODE_ATTRIBUTE);
        let mode_value = self.strings.intern(mode.authored().unwrap_or("none"));
        attributes.attributes.retain(|attribute| attribute.name != mode_name);
        attributes.attributes.push(CompiledAttribute {
            name: mode_name,
            value: mode_value,
        });
        let tag = self.strings.intern("menu");
        let popover_name = self.strings.intern("popover");
        let popover_value = self.strings.intern("auto");
        let popup = self.push(
            CompiledNode {
                parent: Some(select),
                instance: self.expansion.instance,
                kind: CompiledNodeKind::Element(CompiledElement {
                    tag,
                    dom_id: None,
                    classes: Vec::new(),
                    local_id: None,
                    attributes: vec![CompiledAttribute {
                        name: popover_name,
                        value: popover_value,
                    }],
                    inline_style: Vec::new(),
                    on_events: acacia_ui_api::UiEventSet::EMPTY,
                    stop_events: acacia_ui_api::UiEventSet::EMPTY,
                    is_select_picker: true,
                    children: Vec::new(),
                }),
            },
            range,
        );
        let children = self.compile_children(source, index, popup);
        let mut keys = Vec::new();
        for &child in &children {
            let CompiledNodeKind::Element(option) = &self.nodes[child.index() as usize].kind else {
                continue;
            };
            if self.strings.get(option.tag) != Some("option") {
                self.error(
                    range,
                    UiCompileErrorKind::InvalidSelectOptions {
                        reason: "children must be options".to_owned(),
                    },
                );
                continue;
            }
            let authored_key = option.attributes.iter().find_map(|attribute| {
                (self.strings.get(attribute.name) == Some("value"))
                    .then(|| self.strings.get(attribute.value).unwrap_or_default().to_owned())
            });
            let key = authored_key.clone().unwrap_or_else(|| {
                option
                    .children
                    .iter()
                    .filter_map(|child| match self.nodes[child.index() as usize].kind {
                        CompiledNodeKind::Text(text) => self.strings.get(text),
                        _ => None,
                    })
                    .collect()
            });
            if authored_key.is_none() {
                let name = self.strings.intern("value");
                let value = self.strings.intern(&key);
                if let CompiledNodeKind::Element(option) = &mut self.nodes[child.index() as usize].kind {
                    option.attributes.push(CompiledAttribute { name, value });
                }
            }
            if keys.contains(&key) {
                self.error(
                    range,
                    UiCompileErrorKind::InvalidSelectOptions {
                        reason: format!("duplicate option key '{key}'"),
                    },
                );
            }
            keys.push(key);
        }
        if let CompiledNodeKind::Element(element) = &mut self.nodes[popup.index() as usize].kind {
            element.children = children;
        }
        popup
    }
}
