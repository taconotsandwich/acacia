//! The presentation writes of an editor window. A window's code runs on the
//! session thread, where the UI proxy records writes for the owning thread and
//! refuses live reads, so a write answers whether it was taken and the world's
//! own verdict stays on the thread that applies it.

use super::UiPresentation;
use acacia_ui_api::{
    UiBool, UiCollectionId, UiCommandBindingUpdates, UiCommandBindingValue, UiCommandCollectionChanges,
    UiCommandCollectionRecords, UiCommandId, UiCommandResultValueData, UiCommandStateName, UiCommandTargetClass,
    UiCommandTargetStateFlag, UiCommandTargetValue, UiElementId, UiMessageWriter, UiPresentationCommandData,
    UiPropertyId, UiPropertyValue, UiPropertyValueData, UiStateId,
    presentation::{UiBindingWrite, UiCollectionChange, UiCollectionRecord, UiValue, push_str},
};

impl UiPresentation {
    fn write(
        &self,
        build: impl FnOnce(&mut UiMessageWriter) -> Result<UiPresentationCommandData, String>,
    ) -> Result<bool, String> {
        self.command(build).map(|value| value.is_some())
    }

    fn write_control_property(
        &self,
        element: UiElementId,
        property: UiPropertyId,
        value: UiPropertyValueData,
    ) -> Result<bool, String> {
        self.write(|_| {
            Ok(UiPresentationCommandData::WriteControlProperty(UiCommandTargetValue {
                command: UiCommandId::new(1),
                element,
                property,
                value: UiPropertyValue::new(value),
            }))
        })
    }

    /// The identifier of a custom state, interned by name.
    pub fn resolve_state(&self, name: &str) -> Result<UiStateId, String> {
        if name.trim().is_empty() {
            return Err("A custom state name must not be empty".into());
        }
        match self.command(|writer| {
            Ok(UiPresentationCommandData::ResolveState(UiCommandStateName {
                command: UiCommandId::new(1),
                name: push_str(writer, name).map_err(|error| error.to_string())?,
            }))
        })? {
            Some(UiCommandResultValueData::State(state)) => Ok(state),
            _ => Err("Failed to resolve the UI custom state".into()),
        }
    }

    pub fn set_state(&self, element: UiElementId, state: UiStateId, enabled: bool) -> Result<bool, String> {
        self.write(|_| {
            Ok(UiPresentationCommandData::TrySetState(UiCommandTargetStateFlag {
                command: UiCommandId::new(1),
                element,
                state,
                enabled: UiBool::new(enabled),
            }))
        })
    }

    pub fn set_class(&self, element: UiElementId, class: &str, enabled: bool) -> Result<bool, String> {
        self.write(|writer| {
            Ok(UiPresentationCommandData::TrySetClass(UiCommandTargetClass {
                command: UiCommandId::new(1),
                element,
                class: push_str(writer, class).map_err(|error| error.to_string())?,
                enabled: UiBool::new(enabled),
            }))
        })
    }

    /// Write the slot an authored binding name derives.
    pub fn set_binding(&self, binding: &str, value: impl Into<UiValue>) -> Result<bool, String> {
        let Some(document_instance) = self.document_instance()? else {
            return Ok(false);
        };
        let value = value.into();
        self.write(|writer| {
            Ok(UiPresentationCommandData::TrySetBinding(UiCommandBindingValue {
                command: UiCommandId::new(1),
                document_instance,
                binding: acacia_ui_api::UiBindingId::from_name(binding),
                value: value.write(writer).map_err(|error| error.to_string())?,
            }))
        })
    }

    /// Write many binding slots as one transaction.
    pub fn apply_bindings(&self, updates: &[UiBindingWrite]) -> Result<bool, String> {
        let Some(document_instance) = self.document_instance()? else {
            return Ok(false);
        };
        self.write(|writer| {
            let updates = updates
                .iter()
                .map(|update| update.write(writer).map_err(|error| error.to_string()))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(UiPresentationCommandData::ApplyBindings(UiCommandBindingUpdates {
                command: UiCommandId::new(1),
                document_instance,
                updates: writer.push_list(&updates).map_err(|error| error.to_string())?,
            }))
        })
    }

    /// Replace everything the collection an authored name derives holds.
    pub fn replace_collection(&self, collection: &str, records: &[UiCollectionRecord]) -> Result<bool, String> {
        let Some(document_instance) = self.document_instance()? else {
            return Ok(false);
        };
        self.write(|writer| {
            let records = records
                .iter()
                .map(|record| record.write(writer).map_err(|error| error.to_string()))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(UiPresentationCommandData::ReplaceCollection(
                UiCommandCollectionRecords {
                    command: UiCommandId::new(1),
                    document_instance,
                    collection: UiCollectionId::from_name(collection),
                    records: writer.push_list(&records).map_err(|error| error.to_string())?,
                },
            ))
        })
    }

    /// Apply an ordered diff to a collection as one transaction: a change
    /// naming a record the fold does not hold refuses the whole diff.
    pub fn apply_collection_diff(&self, collection: &str, changes: &[UiCollectionChange]) -> Result<bool, String> {
        let Some(document_instance) = self.document_instance()? else {
            return Ok(false);
        };
        self.write(|writer| {
            let changes = changes
                .iter()
                .map(|change| change.write(writer).map_err(|error| error.to_string()))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(UiPresentationCommandData::ApplyCollectionDiff(
                UiCommandCollectionChanges {
                    command: UiCommandId::new(1),
                    document_instance,
                    collection: UiCollectionId::from_name(collection),
                    changes: writer.push_list(&changes).map_err(|error| error.to_string())?,
                },
            ))
        })
    }

    pub fn set_number(&self, element: UiElementId, number: f64) -> Result<bool, String> {
        if !number.is_finite() {
            return Err("A UI numeric value must be finite".into());
        }
        self.write_control_property(element, UiPropertyId::VALUE, UiPropertyValueData::Number(number))
    }

    pub fn set_checked(&self, element: UiElementId, checked: bool) -> Result<bool, String> {
        self.write_control_property(
            element,
            UiPropertyId::CHECKED,
            UiPropertyValueData::Boolean(UiBool::new(checked)),
        )
    }

    pub fn set_enabled(&self, element: UiElementId, enabled: bool) -> Result<bool, String> {
        self.write_control_property(
            element,
            UiPropertyId::ENABLED,
            UiPropertyValueData::Boolean(UiBool::new(enabled)),
        )
    }

    pub fn set_visible(&self, element: UiElementId, visible: bool) -> Result<bool, String> {
        self.write_control_property(
            element,
            UiPropertyId::VISIBLE,
            UiPropertyValueData::Boolean(UiBool::new(visible)),
        )
    }
}
