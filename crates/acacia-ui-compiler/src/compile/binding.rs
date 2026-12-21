//! Compiling binding attributes into the named slots a consumer writes.

use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UIBindingId, UIPropertyId, UISelectionMode};
use acacia_ui_core::authoring::BIND_STYLE_ATTRIBUTE;
use acacia_ui_core::node_document::{
    INDEX_REFERENCE, ITEM_REFERENCE, KEY_REFERENCE, UIBindingKind, UIBindingSlotDef, UIBindingSurface, UIBindingTarget,
    UIElementBinding, UIItemBindingDef, UIItemSource, binding_inverts, binding_selection_mode, bound_property,
};
use uuid::Uuid;

use crate::compile::{DocumentBuilder, is_authoring_identity};
use crate::diagnostic::UICompileErrorKind;
use crate::source::{UISourceElement, UISourceRange};

impl DocumentBuilder<'_> {
    pub(crate) fn record_bindings(
        &mut self,
        element: &UISourceElement,
        id: Uuid,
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
        let surface = UIBindingSurface {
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
            if bang && kind != UIBindingKind::Boolean {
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
            let target = UIBindingTarget::Property(target);
            match self.template {
                Some(template) => {
                    self.record_item_binding(template, id, target, name, slot_name, kind, inverted, range);
                }
                None => self.record_slot_binding(id, target, name, slot_name, kind, inverted, range),
            }
        }
        self.record_style_bindings(element, id, range);
    }

    fn record_style_bindings(&mut self, element: &UISourceElement, id: Uuid, range: UISourceRange) {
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
        id: Uuid,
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

        let matching: Vec<u32> = self
            .inline_declarations
            .get(&id)
            .map(|decls| {
                decls
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, decl)| (decl.value.custom_property() == Some(prop)).then_some(idx as u32))
                    .collect()
            })
            .unwrap_or_default();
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

        let target = UIBindingTarget::CustomProperty { declaration };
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
                let Some(field_id) = self.item_field(field, UIBindingKind::Number, range) else {
                    return;
                };
                self.item_bindings.push(UIItemBindingDef {
                    template,
                    element: id,
                    target,
                    source: UIItemSource::Field(field_id),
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
                let Some(slot) = self.binding_slot(source, UIBindingKind::Number, range) else {
                    return;
                };
                self.bindings.push(UIElementBinding {
                    element: id,
                    target,
                    slot,
                    inverted: false,
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_slot_binding(
        &mut self,
        id: Uuid,
        target: UIBindingTarget,
        attribute: &str,
        value: &str,
        kind: UIBindingKind,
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
        self.bindings.push(UIElementBinding {
            element: id,
            target,
            slot,
            inverted,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn record_item_binding(
        &mut self,
        template: u32,
        id: Uuid,
        target: UIBindingTarget,
        attribute: &str,
        value: &str,
        kind: UIBindingKind,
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
        self.item_bindings.push(UIItemBindingDef {
            template,
            element: id,
            target,
            source,
            inverted,
        });
    }

    fn item_source(
        &mut self,
        attribute: &str,
        value: &str,
        kind: UIBindingKind,
        range: UISourceRange,
    ) -> Option<UIItemSource> {
        if value == KEY_REFERENCE {
            return Some(UIItemSource::Key);
        }
        if value == INDEX_REFERENCE {
            return Some(UIItemSource::Index);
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
            return self.item_field(field, kind, range).map(UIItemSource::Field);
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

    fn binding_slot(&mut self, name: &str, kind: UIBindingKind, range: UISourceRange) -> Option<u32> {
        let id = UIBindingId::from_name(name);
        let known = self
            .binding_slots
            .iter()
            .position(|slot| slot.id == id)
            .map(|index| (index as u32, self.binding_slots[index].clone()));
        let Some((index, slot)) = known else {
            self.binding_slots.push(UIBindingSlotDef {
                id,
                name: name.to_owned(),
                kind,
            });
            return Some(self.binding_slots.len() as u32 - 1);
        };
        if slot.name != name {
            self.error(
                range,
                UICompileErrorKind::BindingNameCollision {
                    name: name.to_owned(),
                    other: slot.name,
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

pub(crate) fn is_custom_property_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("--") else {
        return false;
    };
    !rest.is_empty()
        && rest
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') || !ch.is_ascii())
}

pub(crate) fn is_style_binding_slot_name(source: &str) -> bool {
    !matches!(source, "true" | "false") && source.split('.').all(is_authoring_identity)
}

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
