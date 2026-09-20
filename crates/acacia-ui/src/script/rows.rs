use std::collections::BTreeMap;

use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCollectionFieldId, UiCollectionFieldValue, UiCollectionId, UiDocumentInstanceId,
    UiOptionCollectionKey, UiValue,
};

#[derive(Clone, PartialEq)]
enum Value {
    Text(String),
    Bool(bool),
    Number(f64),
}

#[derive(Clone, PartialEq)]
pub struct UiCollectionRow {
    key: String,
    parent: Option<String>,
    fields: Vec<(&'static str, Value)>,
}

impl UiCollectionRow {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            parent: None,
            fields: Vec::new(),
        }
    }

    pub fn parent(mut self, parent: Option<String>) -> Self {
        self.parent = parent;
        self
    }

    pub fn text(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.fields.push((name, Value::Text(value.into())));
        self
    }

    pub fn flag(mut self, name: &'static str, value: bool) -> Self {
        self.fields.push((name, Value::Bool(value)));
        self
    }

    pub fn number(mut self, name: &'static str, value: f64) -> Self {
        self.fields.push((name, Value::Number(value)));
        self
    }
}

#[derive(Clone, Default)]
pub struct UiCollectionRows(BTreeMap<&'static str, Vec<UiCollectionRow>>);

impl UiCollectionRows {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        name: &'static str,
        rows: Vec<UiCollectionRow>,
    ) -> bool {
        if self.0.get(name) == Some(&rows) {
            return false;
        }
        let records: Vec<_> = rows
            .iter()
            .map(|row| {
                let fields: Vec<_> = row
                    .fields
                    .iter()
                    .map(|(name, value)| UiCollectionFieldValue {
                        field: UiCollectionFieldId::from_name(name),
                        value: match value {
                            Value::Text(text) => commands.text_value(text),
                            Value::Bool(value) => UiValue::boolean(*value),
                            Value::Number(value) => UiValue::number(*value),
                        },
                    })
                    .collect();
                let key = commands.text_key(&row.key);
                let mut record = commands.record(key, &fields);
                record.parent = row
                    .parent
                    .as_ref()
                    .map_or_else(UiOptionCollectionKey::none, |parent| {
                        UiOptionCollectionKey::some(commands.text_key(parent))
                    });
                record
            })
            .collect();
        commands.replace_collection(document, UiCollectionId::from_name(name), &records);
        self.0.insert(name, rows);
        true
    }
}
