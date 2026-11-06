//! Expanding a component instance into the nodes a runtime mounts.

use acacia_ui_core::compiled::{
    CompiledComponentInstance, CompiledInstanceId, CompiledNodeId, CompiledStringId,
};

use crate::compile::component::{ComponentDefinition, is_use_attribute, used_component};
use crate::compile::{DocumentBuilder, Expansion};
use crate::diagnostic::UiCompileErrorKind;
use crate::source::{UiSourceDocument, UiSourceElement, UiSourceRange};

impl DocumentBuilder<'_> {
    /// Replace one `<ui-use>` with the component's body, appending whatever it
    /// expands into to `out`.
    pub(crate) fn expand_use(
        &mut self,
        source: &UiSourceDocument,
        index: u32,
        element: &UiSourceElement,
        range: UiSourceRange,
        parent: Option<CompiledNodeId>,
        out: &mut Vec<CompiledNodeId>,
    ) {
        let Some(name) = used_component(element, range, &mut self.pending) else {
            self.drain_pending();
            return;
        };
        self.drain_pending();
        let Some(definition) = self.components.get(&name).cloned() else {
            self.error(range, UiCompileErrorKind::UnknownComponent { name });
            return;
        };
        if self.expansion.stack.contains(&name) {
            self.error(range, UiCompileErrorKind::RecursiveComponent { name });
            return;
        }
        let Some(arguments) = self.bind_arguments(&definition, element, range) else {
            return;
        };
        let Some(fills) = self.collect_fills(source, index, &definition, range) else {
            return;
        };
        let instance = self.push_instance(&name, range);
        let mut stack = self.expansion.stack.clone();
        stack.push(name);
        self.open_frame(Expansion {
            instance: Some(instance),
            arguments,
            stack,
            fills,
            fills_scope: self.enclosing.len(),
        });
        let body = definition.body;
        for child in &body {
            self.compile_child(source, *child, parent, &body, out);
        }
        self.close_frame();
    }

    /// Record the instance this expansion mounts under.
    fn push_instance(&mut self, name: &str, range: UiSourceRange) -> CompiledInstanceId {
        let component = self.strings.intern(name);
        let id = CompiledInstanceId::new(self.instances.len() as u32);
        self.instances.push(CompiledComponentInstance {
            component,
            parent: self.expansion.instance,
            source: acacia_ui_core::compiled::CompiledSourceLocation {
                document: self
                    .strings
                    .intern(&self.documents[range.document as usize]),
                line: range.start,
            },
        });
        id
    }

    /// The value every parameter takes at one use site, or `None` when the
    /// site does not supply a set the definition accepts.
    fn bind_arguments(
        &mut self,
        definition: &ComponentDefinition,
        element: &UiSourceElement,
        range: UiSourceRange,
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
                    UiCompileErrorKind::UnknownComponentArgument {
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
                    UiCompileErrorKind::InvalidComponentArgument {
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
                    UiCompileErrorKind::MissingComponentArgument {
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

    /// Replace every `$parameter` in `text` with the value this expansion
    /// bound it to.
    ///
    /// Outside a component body nothing is substituted: a `$` an author wrote
    /// in ordinary content is ordinary content. The open component stack, not
    /// the instance, decides that: content projected into a slot is compiled
    /// under the component that holds it but reads the scope it was written
    /// in, so a `$` written at document scope stays a `$` wherever it lands.
    pub(crate) fn substitute(&mut self, text: &str, range: UiSourceRange) -> String {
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
                        UiCompileErrorKind::UnknownComponentParam {
                            name: name.to_owned(),
                        },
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

    /// Substitute `text` and intern the result.
    pub(crate) fn intern_substituted(
        &mut self,
        text: &str,
        range: UiSourceRange,
    ) -> CompiledStringId {
        let text = self.substitute(text, range);
        self.strings.intern(&text)
    }

    /// The value this expansion bound `name` to.
    fn argument(&self, name: &str) -> Option<String> {
        self.expansion
            .arguments
            .iter()
            .find(|(bound, _)| bound == name)
            .map(|(_, value)| value.clone())
    }

    /// Move everything the definition reader found into the error list.
    pub(crate) fn drain_pending(&mut self) {
        for (range, kind) in std::mem::take(&mut self.pending) {
            self.error(range, kind);
        }
    }
}

/// How much of `text` a `$` reference names.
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
