//! Expanding a component instance into node-instance nodes inside the `NodeFile`.

use acacia_ui_core::node_document::{UI_NODE_NAMESPACE, UIComponentInstanceMeta, UISourceLocation};
use uuid::Uuid;

use crate::compile::component::{ComponentDefinition, is_use_attribute};
use crate::compile::{DocumentBuilder, Expansion};
use crate::diagnostic::UICompileErrorKind;
use crate::source::{UISourceDocument, UISourceElement, UISourceRange};

impl DocumentBuilder<'_> {
    /// Replace one component instance tag with the component's body, recording
    /// a node instance whose nodes derive UUIDs via `acacia_node::remap_descendant_id`.
    pub(crate) fn expand_use(
        &mut self,
        source: &UISourceDocument,
        index: u32,
        element: &UISourceElement,
        range: UISourceRange,
        parent: Option<Uuid>,
        out: &mut Vec<Uuid>,
    ) {
        let name = element.tag.clone();
        let Some(definition) = self.components.get(&name).cloned() else {
            return;
        };
        if self.expansion.stack.contains(&name) {
            self.error(range, UICompileErrorKind::RecursiveComponent { name });
            return;
        }
        let Some(arguments) = self.bind_arguments(&definition, element, range) else {
            return;
        };
        let Some(fills) = self.collect_fills(source, index, &definition, range) else {
            return;
        };
        let def_doc = self.documents[definition.range.document as usize].clone();
        let source_path = format!("{def_doc}#{name}");
        let instance_root = self.push_instance(&name, &source_path, range);
        let mut stack = self.expansion.stack.clone();
        stack.push(name);
        self.open_frame(Expansion {
            instance: Some(instance_root),
            source_path: Some(source_path),
            has_emitted_root: false,
            local_seq: 0,
            arguments,
            stack,
            fills,
            fills_scope: self.enclosing.len(),
        });
        let body = definition.body;
        for child in &body {
            self.compile_child(source, *child, parent, out);
        }
        self.close_frame();
    }

    fn push_instance(&mut self, name: &str, source_path: &str, range: UISourceRange) -> Uuid {
        let seq = self.instances.len() as u32;
        let id = Uuid::new_v5(
            &UI_NODE_NAMESPACE,
            format!("{}:instance:{source_path}:{seq}", self.document).as_bytes(),
        );
        self.instances.push(UIComponentInstanceMeta {
            id,
            component: name.to_owned(),
            source_path: source_path.to_owned(),
            parent: self.expansion.instance,
            source: UISourceLocation {
                document: self.documents[range.document as usize].clone(),
                line: range.start,
            },
        });
        id
    }

    fn bind_arguments(
        &mut self,
        definition: &ComponentDefinition,
        element: &UISourceElement,
        range: UISourceRange,
    ) -> Option<Vec<(String, String)>> {
        let mut arguments: Vec<(String, String)> = Vec::with_capacity(definition.params.len());
        let mut supplied: Vec<&str> = Vec::with_capacity(definition.params.len());
        let mut rejected = false;
        for (name, value) in &element.attributes {
            if is_use_attribute(name) {
                continue;
            }
            supplied.push(name);
            let Some(param) = definition.param(name) else {
                self.error(
                    range,
                    UICompileErrorKind::UnknownComponentArgument {
                        component: definition.name.clone(),
                        name: name.clone(),
                    },
                );
                rejected = true;
                continue;
            };
            let value = self.substitute(value, range);
            if !param.param_type.accepts(&value) {
                self.error(
                    range,
                    UICompileErrorKind::InvalidComponentArgument {
                        name: name.clone(),
                        expected: param.param_type.name(),
                        value,
                    },
                );
                rejected = true;
                continue;
            }
            arguments.push((name.clone(), value));
        }
        for param in &definition.params {
            if supplied.iter().any(|name| *name == param.name) {
                continue;
            }
            let Some(default) = param.default.clone() else {
                self.error(
                    range,
                    UICompileErrorKind::MissingComponentArgument {
                        component: definition.name.clone(),
                        name: param.name.clone(),
                    },
                );
                rejected = true;
                continue;
            };
            arguments.push((param.name.clone(), default));
        }
        (!rejected).then_some(arguments)
    }

    pub(crate) fn substitute(&mut self, text: &str, range: UISourceRange) -> String {
        if self.expansion.stack.is_empty() || !text.contains('$') {
            return text.to_owned();
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            let end = reference_end(after);
            if end == 0 {
                out.push('$');
                rest = after;
                continue;
            }
            let name = &after[..end];
            match self.argument(name) {
                Some(value) => out.push_str(&value),
                None => {
                    self.error(
                        range,
                        UICompileErrorKind::UnknownComponentParam { name: name.to_owned() },
                    );
                    out.push('$');
                    out.push_str(name);
                }
            }
            rest = &after[end..];
        }
        out.push_str(rest);
        out
    }

    fn argument(&self, name: &str) -> Option<String> {
        self.expansion
            .arguments
            .iter()
            .find(|(bound, _)| bound == name)
            .map(|(_, value)| value.clone())
    }

    pub(crate) fn drain_pending(&mut self) {
        for (range, kind) in std::mem::take(&mut self.pending) {
            self.error(range, kind);
        }
    }
}

fn reference_end(text: &str) -> usize {
    let mut end = 0;
    for (offset, character) in text.char_indices() {
        let is_start = offset == 0 && character.is_ascii_alphabetic();
        let is_rest = offset > 0 && (character.is_ascii_alphanumeric() || character == '_');
        if !is_start && !is_rest {
            break;
        }
        end = offset + character.len_utf8();
    }
    end
}
