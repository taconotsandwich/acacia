use crate::{compile::DocumentBuilder, diagnostic::UiCompileErrorKind, source::UiSourceRange};
use acacia_ui_core::compiled::{CompiledElement, CompiledNodeId, CompiledNodeKind};

impl DocumentBuilder<'_> {
    pub(crate) fn validate_panel(&mut self, id: CompiledNodeId, range: UiSourceRange) {
        let CompiledNodeKind::Element(element) = &self.nodes[id.index() as usize].kind else {
            return;
        };
        let tag = self.strings.get(element.tag).unwrap_or_default();
        let reason = match tag {
            "acacia-tabs" => self.validate_tabs(element),
            "acacia-split-view" => {
                let mut panes = 0;
                let mut stray_text = false;
                for child in &element.children {
                    match &self.nodes[child.index() as usize].kind {
                        CompiledNodeKind::Element(_) => panes += 1,
                        CompiledNodeKind::Text(text) => {
                            stray_text |= !self.strings.get(*text).unwrap_or_default().trim().is_empty()
                        }
                    }
                }
                (panes != 2 || stray_text)
                    .then_some("write exactly two direct content panes and put text inside them".to_owned())
            }
            "details" => {
                let summaries = element
                    .children
                    .iter()
                    .filter(|id| {
                        matches!(&self.nodes[id.index() as usize].kind,
                    CompiledNodeKind::Element(child) if self.strings.get(child.tag) == Some("summary"))
                    })
                    .count();
                (summaries != 1).then_some("write exactly one direct <summary> for the disclosure".to_owned())
            }
            _ => None,
        };
        if let Some(reason) = reason {
            self.error(
                range,
                UiCompileErrorKind::InvalidPanel {
                    tag: tag.to_owned(),
                    reason,
                },
            );
        }
    }

    fn validate_tabs(&self, element: &CompiledElement) -> Option<String> {
        let children = element
            .children
            .iter()
            .filter_map(|id| match &self.nodes[id.index() as usize].kind {
                CompiledNodeKind::Element(child) => Some(child),
                _ => None,
            })
            .collect::<Vec<_>>();
        let value = |element: &CompiledElement| {
            element
                .attributes
                .iter()
                .find(|attribute| self.strings.get(attribute.name) == Some("value"))
                .and_then(|attribute| self.strings.get(attribute.value))
        };
        let mut keys = Vec::new();
        for child in &children {
            if self.strings.get(child.tag) != Some("acacia-tab") {
                continue;
            }
            let Some(key) = value(child).filter(|value| !value.is_empty()) else {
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
            match self.strings.get(child.tag) {
                Some("acacia-tab") => continue,
                Some("acacia-tab-panel") => {}
                _ => {
                    return Some("tabs may only contain <acacia-tab> and <acacia-tab-panel> children".into());
                }
            }
            let Some(key) = value(child).filter(|key| keys.contains(key)) else {
                return Some("each content pane needs the value of its tab".into());
            };
            if panels.contains(&key) {
                return Some(format!("tab value '{key}' has more than one content pane"));
            }
            panels.push(key);
        }
        if let Some(initial) = value(element)
            && !keys.contains(&initial)
        {
            return Some(format!("initial value '{initial}' names no tab"));
        }
        None
    }
}
