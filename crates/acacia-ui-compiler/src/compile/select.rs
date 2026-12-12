//! Popup subgraph for a select's option and optgroup children, and the button
//! a select may be written with in front of them.

use super::*;
use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UiSelectionMode};

impl DocumentBuilder<'_> {
    /// Compile a select's children: its options and optgroups into the picker,
    /// and a `button` written as its first element into a child of the select
    /// itself, after the picker. The button is what the select shows, with
    /// a `selectedcontent` in it mirroring the selected option.
    pub(super) fn compile_select(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        select: CompiledNodeId,
        range: UiSourceRange,
        attributes: &mut CompiledAttributes,
    ) -> Vec<CompiledNodeId> {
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
                    capture_events: acacia_ui_api::UiEventSet::EMPTY,
                    capture_stop_events: acacia_ui_api::UiEventSet::EMPTY,
                    is_select_picker: true,
                    children: Vec::new(),
                }),
            },
            range,
        );
        let siblings = source.node(index).map(|node| node.children.clone()).unwrap_or_default();
        // Only a button that is the first element counts as the select's own.
        let button = siblings
            .iter()
            .find_map(|&child| Some((child, source.node(child)?.element()?.tag == "button")))
            .and_then(|(child, is_button)| is_button.then_some(child));
        let mut children = Vec::with_capacity(siblings.len());
        for &child in siblings.iter().filter(|&&child| Some(child) != button) {
            self.compile_child(source, child, Some(popup), &mut children);
        }
        let mut keys = Vec::new();
        for &child in &children {
            let tag = match &self.nodes[child.index() as usize].kind {
                CompiledNodeKind::Element(element) => self.strings.get(element.tag),
                CompiledNodeKind::Text(_) => continue,
            };
            match tag {
                Some("option") => self.register_static_option(child, range, &mut keys),
                Some("optgroup") => self.validate_optgroup_children(child, range, &mut keys),
                _ => self.error(
                    range,
                    UiCompileErrorKind::InvalidSelectOptions {
                        reason: "children must be options or optgroups".to_owned(),
                    },
                ),
            }
        }
        if let CompiledNodeKind::Element(element) = &mut self.nodes[popup.index() as usize].kind {
            element.children = children;
        }
        let mut compiled = vec![popup];
        if let Some(button) = button {
            self.compile_child(source, button, Some(select), &mut compiled);
        }
        compiled
    }

    pub(crate) fn validate_optgroup_children(
        &mut self,
        optgroup: CompiledNodeId,
        range: UiSourceRange,
        keys: &mut Vec<String>,
    ) {
        let children = match &self.nodes[optgroup.index() as usize].kind {
            CompiledNodeKind::Element(element) => element.children.clone(),
            CompiledNodeKind::Text(_) => return,
        };
        for child in children {
            let tag = match &self.nodes[child.index() as usize].kind {
                CompiledNodeKind::Element(element) => self.strings.get(element.tag),
                CompiledNodeKind::Text(_) => continue,
            };
            if tag == Some("option") {
                self.register_static_option(child, range, keys);
            } else {
                self.error(
                    range,
                    UiCompileErrorKind::InvalidSelectOptions {
                        reason: "optgroup children must be options".to_owned(),
                    },
                );
            }
        }
    }

    fn register_static_option(&mut self, child: CompiledNodeId, range: UiSourceRange, keys: &mut Vec<String>) {
        let CompiledNodeKind::Element(option) = &self.nodes[child.index() as usize].kind else {
            return;
        };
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
}
