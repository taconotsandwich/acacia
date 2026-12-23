//! Diff-gated collection row publisher writing through [`Document::replace_collection`].

use std::collections::BTreeMap;

use acacia_ui_api::{
    UICollectionField, UICollectionFieldId, UICollectionId, UICollectionKey, UICollectionRecord, UIValue,
};

use super::Document;

/// One keyed row for a UI collection view.
#[derive(Clone, Debug, PartialEq)]
pub struct UICollectionRow {
    key: String,
    parent: Option<String>,
    fields: Vec<(&'static str, UIValue)>,
}

impl UICollectionRow {
    /// Start a root row keyed by `key`.
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            parent: None,
            fields: Vec::new(),
        }
    }

    /// Place this row under `parent` in a tree-shaped collection.
    pub fn parent(mut self, parent: Option<String>) -> Self {
        self.parent = parent;
        self
    }

    /// Add a text field.
    pub fn text(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.fields.push((name, UIValue::Text(value.into())));
        self
    }

    /// Add a boolean field.
    pub fn flag(mut self, name: &'static str, value: bool) -> Self {
        self.fields.push((name, UIValue::Boolean(value)));
        self
    }

    /// Add a numeric field.
    pub fn number(mut self, name: &'static str, value: f64) -> Self {
        self.fields.push((name, UIValue::Number(value)));
        self
    }

    fn to_record(&self) -> UICollectionRecord {
        UICollectionRecord {
            key: UICollectionKey::Text(self.key.clone()),
            parent: self.parent.as_ref().map(|p| UICollectionKey::Text(p.clone())),
            fields: self
                .fields
                .iter()
                .map(|(name, value)| UICollectionField {
                    field: UICollectionFieldId::from_name(name),
                    value: value.clone(),
                })
                .collect(),
        }
    }
}

/// Remembers what each collection last published and writes through
/// [`Document::replace_collection`] only when a collection's rows change.
#[derive(Clone, Debug, Default)]
pub struct UICollectionRows {
    published: BTreeMap<&'static str, Vec<UICollectionRow>>,
}

impl UICollectionRows {
    /// Forget every published collection so the next publish writes fresh rows.
    pub fn clear(&mut self) {
        self.published.clear();
    }

    /// Publish `rows` into collection `name` when they differ from what was
    /// last published, returning `true` if updated.
    ///
    /// Rows the document refuses are logged and count as published, so that a
    /// caller that offers them again every frame hears of them once. Rows for
    /// a canvas that mounts no document wait for one.
    pub fn publish(&mut self, document: &Document<'_>, name: &'static str, rows: Vec<UICollectionRow>) -> bool {
        if self.published.get(name) == Some(&rows) {
            return false;
        }
        let records: Vec<UICollectionRecord> = rows.iter().map(UICollectionRow::to_record).collect();
        let published = document.replace_collection(UICollectionId::from_name(name), &records);
        if let Err(error) = published {
            if !document.is_mounted() {
                return false;
            }
            tracing::error!(target: "acacia_ui::dom", "publishing the rows of collection {name:?} failed: {error}");
        }
        self.published.insert(name, rows);
        published.is_ok()
    }
}
