//! The presentation writes of an editor window. A window's code runs on the
//! session thread, where the UI proxy records writes for the owning thread and
//! refuses live reads, so a write answers whether it was taken and the world's
//! own verdict stays on the thread that applies it.

use super::{UIPresentation, UIPresentationError, entity_to_wire};
use acacia_core::Entity;
use acacia_ui_api::{
    UIBool, UICollectionId, UICommandBindingUpdates, UICommandBindingValue, UICommandCollectionChanges,
    UICommandCollectionRecords, UICommandId, UICommandResultValueData, UICommandStateName, UICommandTarget,
    UICommandTargetClass, UICommandTargetStateFlag, UICommandTargetValue, UIMessageWriter, UIPresentationCommandData,
    UIPropertyId, UIPropertyValue, UIPropertyValueData, UIStateId,
    presentation::{UIBindingWrite, UICollectionChange, UICollectionRecord, UIValue, push_str},
};

impl UIPresentation {
    fn write(
        &self,
        build: impl FnOnce(&mut UIMessageWriter) -> Result<UIPresentationCommandData, UIPresentationError>,
    ) -> Result<bool, UIPresentationError> {
        self.command(build).map(|value| value.is_some())
    }

    fn write_control_property(
        &self,
        element: Entity,
        property: UIPropertyId,
        value: UIPropertyValueData,
    ) -> Result<bool, UIPresentationError> {
        self.write(|_| {
            Ok(UIPresentationCommandData::WriteControlProperty(UICommandTargetValue {
                command: UICommandId::new(1),
                element: entity_to_wire(element),
                property,
                value: UIPropertyValue::new(value),
            }))
        })
    }

    /// The identifier of a custom state, interned by name.
    pub fn resolve_state(&self, name: &str) -> Result<UIStateId, UIPresentationError> {
        if name.trim().is_empty() {
            return Err(UIPresentationError::EmptyStateName);
        }
        match self.command(|writer| {
            Ok(UIPresentationCommandData::ResolveState(UICommandStateName {
                command: UICommandId::new(1),
                name: push_str(writer, name)?,
            }))
        })? {
            Some(UICommandResultValueData::State(state)) => Ok(state),
            _ => Err(UIPresentationError::UnresolvedState),
        }
    }

    pub fn set_state(&self, element: Entity, state: UIStateId, enabled: bool) -> Result<bool, UIPresentationError> {
        self.write(|_| {
            Ok(UIPresentationCommandData::TrySetState(UICommandTargetStateFlag {
                command: UICommandId::new(1),
                element: entity_to_wire(element),
                state,
                enabled: UIBool::new(enabled),
            }))
        })
    }

    pub fn set_class(&self, element: Entity, class: &str, enabled: bool) -> Result<bool, UIPresentationError> {
        self.write(|writer| {
            Ok(UIPresentationCommandData::TrySetClass(UICommandTargetClass {
                command: UICommandId::new(1),
                element: entity_to_wire(element),
                class: push_str(writer, class)?,
                enabled: UIBool::new(enabled),
            }))
        })
    }

    /// Write the slot an authored binding name derives.
    pub fn set_binding(&self, binding: &str, value: impl Into<UIValue>) -> Result<bool, UIPresentationError> {
        let Some(document_instance) = self.document_instance()? else {
            return Ok(false);
        };
        let value = value.into();
        self.write(|writer| {
            Ok(UIPresentationCommandData::TrySetBinding(UICommandBindingValue {
                command: UICommandId::new(1),
                document_instance,
                binding: acacia_ui_api::UIBindingId::from_name(binding),
                value: value.write(writer)?,
            }))
        })
    }

    /// Write many binding slots as one transaction.
    pub fn apply_bindings(&self, updates: &[UIBindingWrite]) -> Result<bool, UIPresentationError> {
        let Some(document_instance) = self.document_instance()? else {
            return Ok(false);
        };
        self.write(|writer| {
            let updates = updates
                .iter()
                .map(|update| update.write(writer))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(UIPresentationCommandData::ApplyBindings(UICommandBindingUpdates {
                command: UICommandId::new(1),
                document_instance,
                updates: writer.push_list(&updates)?,
            }))
        })
    }

    /// Replace everything the collection an authored name derives holds.
    pub fn replace_collection(
        &self,
        collection: &str,
        records: &[UICollectionRecord],
    ) -> Result<bool, UIPresentationError> {
        let Some(document_instance) = self.document_instance()? else {
            return Ok(false);
        };
        self.write(|writer| {
            let records = records
                .iter()
                .map(|record| record.write(writer))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(UIPresentationCommandData::ReplaceCollection(
                UICommandCollectionRecords {
                    command: UICommandId::new(1),
                    document_instance,
                    collection: UICollectionId::from_name(collection),
                    records: writer.push_list(&records)?,
                },
            ))
        })
    }

    /// Apply an ordered diff to a collection as one transaction: a change
    /// naming a record the fold does not hold refuses the whole diff.
    pub fn apply_collection_diff(
        &self,
        collection: &str,
        changes: &[UICollectionChange],
    ) -> Result<bool, UIPresentationError> {
        let Some(document_instance) = self.document_instance()? else {
            return Ok(false);
        };
        self.write(|writer| {
            let changes = changes
                .iter()
                .map(|change| change.write(writer))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(UIPresentationCommandData::ApplyCollectionDiff(
                UICommandCollectionChanges {
                    command: UICommandId::new(1),
                    document_instance,
                    collection: UICollectionId::from_name(collection),
                    changes: writer.push_list(&changes)?,
                },
            ))
        })
    }

    pub fn set_number(&self, element: Entity, number: f64) -> Result<bool, UIPresentationError> {
        if !number.is_finite() {
            return Err(UIPresentationError::NonFiniteNumber);
        }
        self.write_control_property(element, UIPropertyId::VALUE, UIPropertyValueData::Number(number))
    }

    pub fn set_checked(&self, element: Entity, checked: bool) -> Result<bool, UIPresentationError> {
        self.write_control_property(
            element,
            UIPropertyId::CHECKED,
            UIPropertyValueData::Boolean(UIBool::new(checked)),
        )
    }

    pub fn set_enabled(&self, element: Entity, enabled: bool) -> Result<bool, UIPresentationError> {
        self.write_control_property(
            element,
            UIPropertyId::ENABLED,
            UIPropertyValueData::Boolean(UIBool::new(enabled)),
        )
    }

    pub fn set_hidden(&self, element: Entity, hidden: bool) -> Result<bool, UIPresentationError> {
        self.write_control_property(
            element,
            UIPropertyId::HIDDEN,
            UIPropertyValueData::Boolean(UIBool::new(hidden)),
        )
    }

    pub(crate) fn try_focus(&self, element: Entity) -> Result<bool, UIPresentationError> {
        self.write(|_| {
            Ok(UIPresentationCommandData::TryFocus(UICommandTarget {
                command: UICommandId::new(1),
                element: entity_to_wire(element),
            }))
        })
    }
}
