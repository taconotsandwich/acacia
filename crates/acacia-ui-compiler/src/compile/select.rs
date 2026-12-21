//! Popup subgraph for a select's option and optgroup children, and the button
//! a select may be written with in front of them.

use super::*;
use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UISelectionMode};

impl DocumentBuilder<'_> {
    pub(super) fn compile_select(
        &mut self,
        source: &UISourceDocument,
        index: u32,
        select: Uuid,
        range: UISourceRange,
        attributes: &mut CompiledAttributes,
    ) -> Vec<Uuid> {
        let value = |name: &str| {
            attributes
                .attributes
                .iter()
                .find_map(|(attr_name, attr_val)| (attr_name == name).then_some(attr_val.as_str()))
        };
        let mode = UISelectionMode::for_element("select", value(SELECTION_MODE_ATTRIBUTE), value("multiple"));
        let mode_value = mode.authored().unwrap_or("none").to_owned();
        attributes
            .attributes
            .retain(|(attr_name, _)| attr_name != SELECTION_MODE_ATTRIBUTE);
        attributes
            .attributes
            .push((SELECTION_MODE_ATTRIBUTE.to_owned(), mode_value));

        let popup = self.push_node(
            index,
            Some(select),
            range,
            UINodeKind::Element(UIElementNode {
                tag: "menu".to_owned(),
                dom_id: None,
                classes: Vec::new(),
                local_id: None,
                attributes: vec![("popover".to_owned(), "auto".to_owned())],
                inline_style_css: None,
                is_select_picker: true,
                children: Vec::new(),
            }),
        );
        let siblings = source.node(index).map(|node| node.children.clone()).unwrap_or_default();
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
            let tag = match &self.node(child).kind {
                UINodeKind::Element(element) => element.tag.as_str(),
                UINodeKind::Text(_) => continue,
            };
            match tag {
                "option" => self.register_static_option(child, range, &mut keys),
                "optgroup" => self.validate_optgroup_children(child, range, &mut keys),
                _ => self.error(
                    range,
                    UICompileErrorKind::InvalidSelectOptions {
                        reason: "children must be options or optgroups".to_owned(),
                    },
                ),
            }
        }
        if let UINodeKind::Element(element) = &mut self.node_mut(popup).kind {
            element.children = children;
        }
        let mut compiled = vec![popup];
        if let Some(button) = button {
            self.compile_child(source, button, Some(select), &mut compiled);
        }
        compiled
    }

    pub(crate) fn validate_optgroup_children(&mut self, optgroup: Uuid, range: UISourceRange, keys: &mut Vec<String>) {
        let children = match &self.node(optgroup).kind {
            UINodeKind::Element(element) => element.children.clone(),
            UINodeKind::Text(_) => return,
        };
        for child in children {
            let tag = match &self.node(child).kind {
                UINodeKind::Element(element) => element.tag.as_str(),
                UINodeKind::Text(_) => continue,
            };
            if tag == "option" {
                self.register_static_option(child, range, keys);
            } else {
                self.error(
                    range,
                    UICompileErrorKind::InvalidSelectOptions {
                        reason: "optgroup children must be options".to_owned(),
                    },
                );
            }
        }
    }

    fn register_static_option(&mut self, child: Uuid, range: UISourceRange, keys: &mut Vec<String>) {
        let (authored_key, child_ids) = match &self.node(child).kind {
            UINodeKind::Element(option) => (option.attribute("value").map(str::to_owned), option.children.clone()),
            UINodeKind::Text(_) => return,
        };
        let key = authored_key.clone().unwrap_or_else(|| {
            child_ids
                .iter()
                .filter_map(|&cid| match &self.node(cid).kind {
                    UINodeKind::Text(text) => Some(text.as_str()),
                    _ => None,
                })
                .collect()
        });
        if authored_key.is_none()
            && let UINodeKind::Element(option) = &mut self.node_mut(child).kind
        {
            option.attributes.push(("value".to_owned(), key.clone()));
        }
        if keys.contains(&key) {
            self.error(
                range,
                UICompileErrorKind::InvalidSelectOptions {
                    reason: format!("duplicate option key '{key}'"),
                },
            );
        }
        keys.push(key);
    }
}
