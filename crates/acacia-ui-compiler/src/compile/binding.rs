//! Compiling binding attributes into the named slots a consumer writes.

use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UiBindingId, UiPropertyId, UiSelectionMode};
use acacia_ui_core::compiled::{
    CompiledBinding, CompiledBindingKind, CompiledBindingSlot, CompiledBindingSurface, CompiledItemBinding,
    CompiledItemSource, CompiledNodeId, INDEX_REFERENCE, ITEM_REFERENCE, KEY_REFERENCE, binding_inverts,
    binding_selection_mode, bound_property,
};

use crate::compile::{DocumentBuilder, is_authoring_identity};
use crate::diagnostic::UiCompileErrorKind;
use crate::source::{UiSourceElement, UiSourceRange};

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
        element: &UiSourceElement,
        id: CompiledNodeId,
        has_text_slot: bool,
        range: UiSourceRange,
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
            selection_mode: UiSelectionMode::for_element(&element.tag, declared_mode.as_deref(), multiple.as_deref()),
        };
        let mut declared: Vec<UiPropertyId> = Vec::new();
        for (name, value) in &element.attributes {
            let Some(target) = bound_property(name) else {
                continue;
            };
            if declared.contains(&target) {
                self.error(
                    range,
                    UiCompileErrorKind::DuplicateBinding {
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
                    UiCompileErrorKind::EmptyBindingName {
                        attribute: name.clone(),
                    },
                );
                continue;
            }
            if slot_name.starts_with('!') || slot_name.split_whitespace().count() != 1 || slot_name.trim() != slot_name
            {
                self.error(
                    range,
                    UiCompileErrorKind::InvalidBindingName {
                        attribute: name.clone(),
                        value,
                    },
                );
                continue;
            }
            if target == UiPropertyId::TEXT && !has_text_slot {
                self.error(
                    range,
                    UiCompileErrorKind::TextSlotRequired {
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
                    UiCompileErrorKind::InvalidBindingName {
                        attribute: name.clone(),
                        value,
                    },
                );
                continue;
            }
            let inverted = binding_inverts(name) ^ bang;
            match self.template {
                Some(template) => {
                    self.record_item_binding(template, id, target, name, slot_name, kind, inverted, range);
                }
                None => self.record_slot_binding(id, target, name, slot_name, kind, inverted, range),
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
        target: UiPropertyId,
        attribute: &str,
        value: &str,
        kind: CompiledBindingKind,
        inverted: bool,
        range: UiSourceRange,
    ) {
        if value.starts_with('$') {
            self.error(
                range,
                UiCompileErrorKind::ItemReferenceOutsideTemplate {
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
        target: UiPropertyId,
        attribute: &str,
        value: &str,
        kind: CompiledBindingKind,
        inverted: bool,
        range: UiSourceRange,
    ) {
        let Some(source) = self.item_source(attribute, value, kind, range) else {
            return;
        };
        if !source.supplies(kind) {
            self.error(
                range,
                UiCompileErrorKind::UnreadableItemSource {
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
        range: UiSourceRange,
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
                    UiCompileErrorKind::EmptyItemField {
                        attribute: attribute.to_owned(),
                    },
                );
                return None;
            }
            if !is_authoring_identity(field) {
                self.error(
                    range,
                    UiCompileErrorKind::InvalidItemField {
                        attribute: attribute.to_owned(),
                        value: field.to_owned(),
                    },
                );
                return None;
            }
            return self.item_field(field, kind, range).map(CompiledItemSource::Field);
        }
        let kind = if value.starts_with('$') {
            UiCompileErrorKind::UnknownItemReference {
                attribute: attribute.to_owned(),
                value: value.to_owned(),
            }
        } else {
            UiCompileErrorKind::BindingNameInsideTemplate {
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
    fn binding_slot(&mut self, name: &str, kind: CompiledBindingKind, range: UiSourceRange) -> Option<u32> {
        let id = UiBindingId::from_name(name);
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
                UiCompileErrorKind::BindingNameCollision {
                    name: name.to_owned(),
                    other,
                },
            );
            return None;
        }
        if slot.kind != kind {
            self.error(
                range,
                UiCompileErrorKind::ConflictingBindingKind {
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

/// Why `attribute` binds nothing on this element.
fn unbindable(target: UiPropertyId, attribute: &str, tag: &str) -> UiCompileErrorKind {
    match binding_selection_mode(target).authored() {
        Some(mode) => UiCompileErrorKind::SelectionModeRequired {
            attribute: attribute.to_owned(),
            mode,
        },
        None => UiCompileErrorKind::UnbindableTarget {
            attribute: attribute.to_owned(),
            tag: tag.to_owned(),
        },
    }
}
