use super::UIPresentationCommands;
use acacia_ui_api::{
    UICollectionFieldId, UICollectionFieldValue, UICollectionId, UIDocumentInstanceId, UIOptionCollectionKey, UIValue,
};
use std::collections::BTreeMap;

use acacia_value::Value;

#[derive(Clone, PartialEq)]
pub struct UICollectionRow {
    key: String,
    parent: Option<String>,
    fields: Vec<(&'static str, Value)>,
}

impl UICollectionRow {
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
        self.fields.push((name, Value::String(value.into())));
        self
    }

    pub fn flag(mut self, name: &'static str, value: bool) -> Self {
        self.fields.push((name, Value::Bool(value)));
        self
    }

    pub fn number(mut self, name: &'static str, value: f64) -> Self {
        self.fields.push((name, Value::Float(value)));
        self
    }
}

#[derive(Clone, Default)]
pub struct UICollectionRows(BTreeMap<&'static str, Vec<UICollectionRow>>);

impl UICollectionRows {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn publish(
        &mut self,
        commands: &mut UIPresentationCommands,
        document: UIDocumentInstanceId,
        name: &'static str,
        rows: Vec<UICollectionRow>,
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
                    .map(|(name, value)| UICollectionFieldValue {
                        field: UICollectionFieldId::from_name(name),
                        value: match value {
                            Value::String(text) => commands.text_value(text),
                            Value::Bool(value) => UIValue::boolean(*value),
                            Value::Float(value) => UIValue::number(*value),
                            _ => UIValue::none(),
                        },
                    })
                    .collect();
                let key = commands.text_key(&row.key);
                let mut record = commands.record(key, &fields);
                record.parent = row.parent.as_ref().map_or_else(UIOptionCollectionKey::none, |parent| {
                    UIOptionCollectionKey::some(commands.text_key(parent))
                });
                record
            })
            .collect();
        commands.replace_collection(document, UICollectionId::from_name(name), &records);
        self.0.insert(name, rows);
        true
    }
}
