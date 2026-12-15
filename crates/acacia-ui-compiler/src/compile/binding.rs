//! Compiling binding attributes into the named slots a consumer writes.

use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UIBindingId, UIPropertyId, UISelectionMode};
use acacia_ui_core::authoring::BIND_STYLE_ATTRIBUTE;
use acacia_ui_core::compiled::{
    CompiledBinding, CompiledBindingKind, CompiledBindingSlot, CompiledBindingSurface, CompiledBindingTarget,
    CompiledItemBinding, CompiledItemSource, CompiledNodeId, CompiledNodeKind, INDEX_REFERENCE, ITEM_REFERENCE,
    KEY_REFERENCE, binding_inverts, binding_selection_mode, bound_property,
};

use crate::compile::{DocumentBuilder, is_authoring_identity};
use crate::diagnostic::UICompileErrorKind;
use crate::source::{UISourceElement, UISourceRange};

impl DocumentBuilder<'_> {
    /// Record every binding attribute the element declares.
    ///
    /// A binding is checked against what the element itself offers: the tag
    /// decides whether there is a value, a checked state or an image source to
    /// drive, and the authored `aria-multiselectable` or `multiple` decides whether there is a
    /// selection. A document that binds what an element does not have is
    /// rejected here rather than mounting and dropping the write.
    pub(crate) fn record_bindings(
        &mut self,
        element: &UISourceElement,
        id: CompiledNodeId,
        has_text_slot: bool,
        range: UISourceRange,
    ) {
        let declared_mode = element
            .attributes
            .iter()
            .find(|(name, _)| name == SELECTION_MODE_ATTRIBUTE)
            .map(|(_, value)| self.substitute(value, range));
        let input_type = element
            .attributes
            .iter()
            .find(|(name, _)| name == "type")
            .map(|(_, value)| self.substitute(value, range));
        let multiple = element.attribute("multiple").map(|value| self.substitute(value, range));
        let surface = CompiledBindingSurface {
            input_type: input_type.as_deref(),
            tag: &element.tag,
            selection_mode: UISelectionMode::for_element(&element.tag, declared_mode.as_deref(), multiple.as_deref()),
        };
        let mut declared: Vec<UIPropertyId> = Vec::new();
        for (name, value) in &element.attributes {
            let Some(target) = bound_property(name) else {
                continue;
            };
            if declared.contains(&target) {
                self.error(
                    range,
                    UICompileErrorKind::DuplicateBinding {
                        attribute: name.clone(),
                    },
                );
                continue;
            }
            declared.push(target);
            let value = self.substitute(value, range);
            let (bang, slot_name) = match value.strip_prefix('!') {
                Some(rest) => (true, rest),
                None => (false, value.as_str()),
            };
            if slot_name.is_empty() {
                self.error(
                    range,
                    UICompileErrorKind::EmptyBindingName {
                        attribute: name.clone(),
                    },
                );
                continue;
            }
            if slot_name.starts_with('!') || slot_name.split_whitespace().count() != 1 || slot_name.trim() != slot_name
            {
                self.error(
                    range,
                    UICompileErrorKind::InvalidBindingName {
                        attribute: name.clone(),
                        value,
                    },
                );
                continue;
            }
            if target == UIPropertyId::TEXT && !has_text_slot {
                self.error(
                    range,
                    UICompileErrorKind::TextSlotRequired {
                        attribute: name.clone(),
                        tag: element.tag.clone(),
                    },
                );
                continue;
            }
            let Some(kind) = surface.kind_of(target) else {
                self.error(range, unbindable(target, name, &element.tag));
                continue;
            };
            if bang && kind != CompiledBindingKind::Boolean {
                self.error(
                    range,
                    UICompileErrorKind::InvalidBindingName {
                        attribute: name.clone(),
                        value,
                    },
                );
                continue;
            }
            let inverted = binding_inverts(name) ^ bang;
            let target = CompiledBindingTarget::Property(target);
            match self.template {
                Some(template) => {
                    self.record_item_binding(template, id, target, name, slot_name, kind, inverted, range);
                }
                None => self.record_slot_binding(id, target, name, slot_name, kind, inverted, range),
            }
        }
        self.record_style_bindings(element, id, range);
    }

    /// Record every `acacia-bind-style` custom property binding on `element`.
    fn record_style_bindings(&mut self, element: &UISourceElement, id: CompiledNodeId, range: UISourceRange) {
        let mut seen_attribute = false;
        let mut declared_properties: Vec<String> = Vec::new();
        for (name, raw_value) in &element.attributes {
            if name != BIND_STYLE_ATTRIBUTE {
                continue;
            }
            if seen_attribute {
                self.error(
                    range,
                    UICompileErrorKind::DuplicateBinding {
                        attribute: name.clone(),
                    },
                );
                continue;
            }
            seen_attribute = true;
            let value = self.substitute(raw_value, range);
            let trimmed = value.trim();
            if trimmed.is_empty() {
                self.error(
                    range,
                    UICompileErrorKind::InvalidStyleBinding {
                        value,
                        reason: "expected one or more '--property: source' entries".to_owned(),
                    },
                );
                continue;
            }
            // Allow one optional trailing semicolon as in CSS declaration lists.
            let body = trimmed.strip_suffix(';').unwrap_or(trimmed);
            if body.trim().is_empty() {
                self.error(
                    range,
                    UICompileErrorKind::InvalidStyleBinding {
                        value,
                        reason: "expected one or more '--property: source' entries".to_owned(),
                    },
                );
                continue;
            }
            for raw_entry in body.split(';') {
                let entry = raw_entry.trim();
                if entry.is_empty() {
                    self.error(
                        range,
                        UICompileErrorKind::InvalidStyleBinding {
                            value: value.clone(),
                            reason: "empty style binding entry".to_owned(),
                        },
                    );
                    continue;
                }
                self.record_style_binding_entry(id, entry, &mut declared_properties, range);
            }
        }
    }

    fn record_style_binding_entry(
        &mut self,
        id: CompiledNodeId,
        entry: &str,
        declared_properties: &mut Vec<String>,
        range: UISourceRange,
    ) {
        let Some((raw_prop, raw_source)) = entry.split_once(':') else {
            self.error(
                range,
                UICompileErrorKind::InvalidStyleBinding {
                    value: entry.to_owned(),
                    reason: "expected '--property: source'".to_owned(),
                },
            );
            return;
        };
        let prop = raw_prop.trim();
        let source = raw_source.trim();
        if !prop.starts_with("--") {
            self.error(
                range,
                UICompileErrorKind::InvalidStyleBinding {
                    value: entry.to_owned(),
                    reason: format!("'{prop}' is not a CSS custom property; target must start with '--'"),
                },
            );
            return;
        }
        if !is_custom_property_name(prop) {
            self.error(
                range,
                UICompileErrorKind::InvalidStyleBinding {
                    value: entry.to_owned(),
                    reason: format!("'{prop}' is not a valid custom property name"),
                },
            );
            return;
        }
        if declared_properties.iter().any(|existing| existing == prop) {
            self.error(
                range,
                UICompileErrorKind::InvalidStyleBinding {
                    value: entry.to_owned(),
                    reason: format!("duplicate binding for '{prop}' on the same element"),
                },
            );
            return;
        }
        declared_properties.push(prop.to_owned());

        let matching: Vec<u32> = match &self.nodes[id.value() as usize].kind {
            CompiledNodeKind::Element(compiled) => compiled
                .inline_style
                .iter()
                .enumerate()
                .filter_map(|(idx, decl)| (decl.value.custom_property() == Some(prop)).then_some(idx as u32))
                .collect(),
            CompiledNodeKind::Text(_) => Vec::new(),
        };
        let declaration = match matching.as_slice() {
            [declaration] => *declaration,
            [] => {
                self.error(
                    range,
                    UICompileErrorKind::InvalidStyleBinding {
                        value: entry.to_owned(),
                        reason: format!("'{prop}' is not declared in this element's style attribute"),
                    },
                );
                return;
            }
            _ => {
                self.error(
                    range,
                    UICompileErrorKind::InvalidStyleBinding {
                        value: entry.to_owned(),
                        reason: format!("'{prop}' is declared more than once in this element's style attribute"),
                    },
                );
                return;
            }
        };

        if source.is_empty() {
            self.error(
                range,
                UICompileErrorKind::InvalidStyleBinding {
                    value: entry.to_owned(),
                    reason: "missing binding source".to_owned(),
                },
            );
            return;
        }
        if source.starts_with('!') {
            self.error(
                range,
                UICompileErrorKind::InvalidStyleBinding {
                    value: entry.to_owned(),
                    reason: "style bindings cannot be inverted".to_owned(),
                },
            );
            return;
        }

        let target = CompiledBindingTarget::CustomProperty { declaration };
        match self.template {
            Some(template) => {
                if source == KEY_REFERENCE || source == INDEX_REFERENCE {
                    self.error(
                        range,
                        UICompileErrorKind::InvalidStyleBinding {
                            value: entry.to_owned(),
                            reason: format!("'{source}' is not valid here; expected '$item.<field>'"),
                        },
                    );
                    return;
                }
                let Some(field) = source
                    .strip_prefix(ITEM_REFERENCE)
                    .and_then(|rest| rest.strip_prefix('.'))
                else {
                    self.error(
                        range,
                        UICompileErrorKind::InvalidStyleBinding {
                            value: entry.to_owned(),
                            reason: "inside an item template, source must be '$item.<field>'".to_owned(),
                        },
                    );
                    return;
                };
                if !is_authoring_identity(field) {
                    self.error(
                        range,
                        UICompileErrorKind::InvalidStyleBinding {
                            value: entry.to_owned(),
                            reason: format!("'{source}' is not a valid '$item.<field>' reference"),
                        },
                    );
                    return;
                }
                let Some(field_id) = self.item_field(field, CompiledBindingKind::Number, range) else {
                    return;
                };
                self.item_bindings.push(CompiledItemBinding {
                    template,
                    element: id,
                    target,
                    source: CompiledItemSource::Field(field_id),
                    inverted: false,
                });
            }
            None => {
                if source.starts_with('$') {
                    self.error(
                        range,
                        UICompileErrorKind::InvalidStyleBinding {
                            value: entry.to_owned(),
                            reason: format!("'{source}' is only valid inside an item template"),
                        },
                    );
                    return;
                }
                if !is_style_binding_slot_name(source) {
                    self.error(
                        range,
                        UICompileErrorKind::InvalidStyleBinding {
                            value: entry.to_owned(),
                            reason: format!("'{source}' is not a valid binding slot name"),
                        },
                    );
                    return;
                }
                let Some(slot) = self.binding_slot(source, CompiledBindingKind::Number, range) else {
                    return;
                };
                self.bindings.push(CompiledBinding {
                    element: id,
                    target,
                    slot,
                    inverted: false,
                });
            }
        }
    }

    /// Record one binding that reads a declared slot.
    ///
    /// A record reference at document scope is refused rather than taken for a
    /// slot name: `$item.label` outside a template names nothing, and a slot
    /// called `$item.label` is not what the author meant to declare.
    #[allow(clippy::too_many_arguments)]
    fn record_slot_binding(
        &mut self,
        id: CompiledNodeId,
        target: CompiledBindingTarget,
        attribute: &str,
        value: &str,
        kind: CompiledBindingKind,
        inverted: bool,
        range: UISourceRange,
    ) {
        if value.starts_with('$') {
            self.error(
                range,
                UICompileErrorKind::ItemReferenceOutsideTemplate {
                    attribute: attribute.to_owned(),
                    value: value.to_owned(),
                },
            );
            return;
        }
        let Some(slot) = self.binding_slot(value, kind, range) else {
            return;
        };
        self.bindings.push(CompiledBinding {
            element: id,
            target,
            slot,
            inverted,
        });
    }

    /// Record one binding that reads the record being projected.
    ///
    /// Inside a template there are exactly three things to read -- a field of
    /// the record, its key, or where it landed -- and each says what it
    /// carries. A target that holds something else is refused here, so a
    /// projection never has to decide what to do with a value it cannot write.
    #[allow(clippy::too_many_arguments)]
    fn record_item_binding(
        &mut self,
        template: u32,
        id: CompiledNodeId,
        target: CompiledBindingTarget,
        attribute: &str,
        value: &str,
        kind: CompiledBindingKind,
        inverted: bool,
        range: UISourceRange,
    ) {
        let Some(source) = self.item_source(attribute, value, kind, range) else {
            return;
        };
        if !source.supplies(kind) {
            self.error(
                range,
                UICompileErrorKind::UnreadableItemSource {
                    attribute: attribute.to_owned(),
                    value: value.to_owned(),
                    carries: kind.name(),
                },
            );
            return;
        }
        self.item_bindings.push(CompiledItemBinding {
            template,
            element: id,
            target,
            source,
            inverted,
        });
    }

    /// What `value` reads off the record, or the reason it reads nothing.
    fn item_source(
        &mut self,
        attribute: &str,
        value: &str,
        kind: CompiledBindingKind,
        range: UISourceRange,
    ) -> Option<CompiledItemSource> {
        if value == KEY_REFERENCE {
            return Some(CompiledItemSource::Key);
        }
        if value == INDEX_REFERENCE {
            return Some(CompiledItemSource::Index);
        }
        if let Some(field) = value.strip_prefix(ITEM_REFERENCE) {
            let field = field.strip_prefix('.').unwrap_or_default();
            if field.is_empty() {
                self.error(
                    range,
                    UICompileErrorKind::EmptyItemField {
                        attribute: attribute.to_owned(),
                    },
                );
                return None;
            }
            if !is_authoring_identity(field) {
                self.error(
                    range,
                    UICompileErrorKind::InvalidItemField {
                        attribute: attribute.to_owned(),
                        value: field.to_owned(),
                    },
                );
                return None;
            }
            return self.item_field(field, kind, range).map(CompiledItemSource::Field);
        }
        let kind = if value.starts_with('$') {
            UICompileErrorKind::UnknownItemReference {
                attribute: attribute.to_owned(),
                value: value.to_owned(),
            }
        } else {
            UICompileErrorKind::BindingNameInsideTemplate {
                attribute: attribute.to_owned(),
                value: value.to_owned(),
            }
        };
        self.error(range, kind);
        None
    }

    /// The slot `name` names, declaring it when nothing has bound it yet.
    ///
    /// One name is one slot: every element that binds the name is driven by
    /// one write, so a second element has to agree with the first about what
    /// the name carries. Two names that derive one identity would merge into
    /// a slot neither author wrote, so the document is rejected instead.
    fn binding_slot(&mut self, name: &str, kind: CompiledBindingKind, range: UISourceRange) -> Option<u32> {
        let id = UIBindingId::from_name(name);
        let interned = self.strings.intern(name);
        let known = self
            .binding_slots
            .iter()
            .position(|slot| slot.id == id)
            .map(|index| (index as u32, self.binding_slots[index]));
        let Some((index, slot)) = known else {
            self.binding_slots.push(CompiledBindingSlot {
                id,
                name: interned,
                kind,
            });
            return Some(self.binding_slots.len() as u32 - 1);
        };
        if slot.name != interned {
            let other = self.strings.get(slot.name).unwrap_or_default().to_owned();
            self.error(
                range,
                UICompileErrorKind::BindingNameCollision {
                    name: name.to_owned(),
                    other,
                },
            );
            return None;
        }
        if slot.kind != kind {
            self.error(
                range,
                UICompileErrorKind::ConflictingBindingKind {
                    name: name.to_owned(),
                    carries: slot.kind.name(),
                    bound: kind.name(),
                },
            );
            return None;
        }
        Some(index)
    }
}

/// Whether `name` is a syntactically valid CSS custom property identifier.
pub(crate) fn is_custom_property_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("--") else {
        return false;
    };
    !rest.is_empty()
        && rest
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') || !ch.is_ascii())
}

/// Whether `source` is a valid non-template slot name for `acacia-bind-style`.
pub(crate) fn is_style_binding_slot_name(source: &str) -> bool {
    !matches!(source, "true" | "false") && source.split('.').all(is_authoring_identity)
}

/// Why `attribute` binds nothing on this element.
fn unbindable(target: UIPropertyId, attribute: &str, tag: &str) -> UICompileErrorKind {
    match binding_selection_mode(target).authored() {
        Some(mode) => UICompileErrorKind::SelectionModeRequired {
            attribute: attribute.to_owned(),
            mode,
        },
        None => UICompileErrorKind::UnbindableTarget {
            attribute: attribute.to_owned(),
            tag: tag.to_owned(),
        },
    }
}
