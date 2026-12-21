use acacia_ui_core::node_document::{UIElementNode, UINodeKind};
use uuid::Uuid;

use crate::{compile::DocumentBuilder, diagnostic::UICompileErrorKind, source::UISourceRange};

impl DocumentBuilder<'_> {
    pub(crate) fn validate_panel(&mut self, id: Uuid, range: UISourceRange) {
        let UINodeKind::Element(element) = &self.node(id).kind else {
            return;
        };
        let tag = element.tag.clone();
        let reason = match tag.as_str() {
            "acacia-tabs" => self.validate_tabs(element),
            "acacia-split-view" => {
                let mut panes = 0;
                let mut stray_text = false;
                for &child in &element.children {
                    match &self.node(child).kind {
                        UINodeKind::Element(_) => panes += 1,
                        UINodeKind::Text(text) => stray_text |= !text.trim().is_empty(),
                    }
                }
                (panes != 2 || stray_text)
                    .then_some("write exactly two direct content panes and put text inside them".to_owned())
            }
            _ => None,
        };
        if let Some(reason) = reason {
            self.error(range, UICompileErrorKind::InvalidPanel { tag, reason });
        }
    }

    fn validate_tabs(&self, element: &UIElementNode) -> Option<String> {
        let children = element
            .children
            .iter()
            .filter_map(|&id| match &self.node(id).kind {
                UINodeKind::Element(child) => Some(child),
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut keys = Vec::new();
        for child in &children {
            if child.tag != "acacia-tab" {
                continue;
            }
            let Some(key) = child.attribute("value").filter(|value| !value.is_empty()) else {
                return Some("each <acacia-tab> needs a nonempty value".into());
            };
            if keys.contains(&key) {
                return Some(format!("tab value '{key}' is declared twice"));
            }
            keys.push(key);
        }
        if keys.is_empty() {
            return Some("write at least one direct <acacia-tab>".into());
        }
        let mut panels = Vec::new();
        for child in &children {
            match child.tag.as_str() {
                "acacia-tab" => continue,
                "acacia-tab-panel" => {}
                _ => {
                    return Some("tabs may only contain <acacia-tab> and <acacia-tab-panel> children".into());
                }
            }
            let Some(key) = child.attribute("value").filter(|key| keys.contains(key)) else {
                return Some("each content pane needs the value of its tab".into());
            };
            if panels.contains(&key) {
                return Some(format!("tab value '{key}' has more than one content pane"));
            }
            panels.push(key);
        }
        if let Some(initial) = element.attribute("value")
            && !keys.contains(&initial)
        {
            return Some(format!("initial value '{initial}' names no tab"));
        }
        None
    }
}
