//! Compiling binding attributes into the named slots a consumer writes.

use acacia_ui_api::{UiBindingId, UiSelectionMode, SELECTION_MODE_ATTRIBUTE};
use acacia_ui_core::compiled::{
    CompiledBinding, CompiledBindingKind, CompiledBindingSlot, CompiledBindingSurface,
    CompiledBindingTarget, CompiledNodeId,
};

use crate::compile::DocumentBuilder;
use crate::diagnostic::UiCompileErrorKind;
use crate::source::{UiSourceElement, UiSourceRange};

impl DocumentBuilder<'_> {
    /// Record every binding attribute the element declares.
    ///
    /// A binding is checked against what the element itself offers: the tag
    /// decides whether there is a value, a checked state or an image source to
    /// drive, and the authored `selection-mode` decides whether there is a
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
        let surface = CompiledBindingSurface {
            tag: &element.tag,
            selection_mode: UiSelectionMode::from_authored(declared_mode.as_deref()),
        };
        let mut declared: Vec<CompiledBindingTarget> = Vec::new();
        for (name, value) in &element.attributes {
            let Some(target) = CompiledBindingTarget::from_attribute(name) else {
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
            if value.is_empty() {
                self.error(
                    range,
                    UiCompileErrorKind::EmptyBindingName {
                        attribute: name.clone(),
                    },
                );
                continue;
            }
            if value.split_whitespace().count() != 1 || value.trim() != value {
                self.error(
                    range,
                    UiCompileErrorKind::InvalidBindingName {
                        attribute: name.clone(),
                        value,
                    },
                );
                continue;
            }
            if target == CompiledBindingTarget::Text && !has_text_slot {
                self.error(
                    range,
                    UiCompileErrorKind::TextSlotRequired {
                        attribute: name.clone(),
                        tag: element.tag.clone(),
                    },
                );
                continue;
            }
            let Some(kind) = target.kind_on(&surface) else {
                self.error(range, unbindable(target, name, &element.tag));
                continue;
            };
            let Some(slot) = self.binding_slot(&value, kind, range) else {
                continue;
            };
            self.bindings.push(CompiledBinding {
                element: id,
                target,
                slot,
            });
        }
    }

    /// The slot `name` names, declaring it when nothing has bound it yet.
    ///
    /// One name is one slot: every element that binds the name is driven by
    /// one write, so a second element has to agree with the first about what
    /// the name carries. Two names that derive one identity would merge into
    /// a slot neither author wrote, so the document is rejected instead.
    fn binding_slot(
        &mut self,
        name: &str,
        kind: CompiledBindingKind,
        range: UiSourceRange,
    ) -> Option<u32> {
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
fn unbindable(target: CompiledBindingTarget, attribute: &str, tag: &str) -> UiCompileErrorKind {
    match target.selection_mode().authored() {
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
