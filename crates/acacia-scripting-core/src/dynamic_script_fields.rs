use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::field_map::{
    build_hash_collection_index, validate_standalone, DictionaryUpsertOutcome, HashCollectionError,
    HashCollectionIndex, HashCollectionSpec,
};

/// Process-monotonic source of per-field change stamps. Every
/// [`DynamicScriptFields::set`] draws the next value, so a stamp uniquely
/// identifies one write across the whole process image. A managed string-field
/// cache reads a field's current stamp through the version probe and skips
/// re-materialising the bytes into a `string` while the stamp is unchanged.
///
/// Stamps start at 1 so `0` is a reserved "absent" sentinel: the version probe
/// reports `0` for a field with no stored value, which the managed getter maps
/// to `null` without an extra copy-out call.
static NEXT_DYNAMIC_VERSION: AtomicU64 = AtomicU64::new(1);

pub type DynamicDictionaryEntry = (Vec<u8>, Vec<u8>);

fn next_dynamic_version() -> u64 {
    NEXT_DYNAMIC_VERSION.fetch_add(1, Ordering::Relaxed)
}

/// Encoding used for an ECS-backed dynamic serialized field value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DynamicFieldEncoding {
    /// Authoritative generated binary storage shared with managed field accessors.
    Binary = 0,
}

impl DynamicFieldEncoding {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Binary),
            _ => None,
        }
    }
}

/// One dynamic serialized field value.
///
/// `version` is a monotonic change stamp assigned by
/// [`DynamicScriptFields::set`]; it is metadata carried alongside the value, not
/// part of value identity. Two values with equal `encoding` and `bytes` are
/// equal regardless of their stamps, so equality assertions and the wire format
/// are unaffected by the caching machinery.
#[derive(Debug, Clone)]
pub struct DynamicFieldValue {
    pub encoding: DynamicFieldEncoding,
    pub bytes: Vec<u8>,
    pub version: u64,
}

impl PartialEq for DynamicFieldValue {
    fn eq(&self, other: &Self) -> bool {
        self.encoding == other.encoding && self.bytes == other.bytes
    }
}

impl Eq for DynamicFieldValue {}

impl DynamicFieldValue {
    /// Construct a value with the stamp left at `0`. The stamp is overwritten
    /// with a fresh monotonic value the moment the value is stored through
    /// [`DynamicScriptFields::set`], so callers never mint stamps themselves.
    pub fn binary(bytes: Vec<u8>) -> Self {
        Self {
            encoding: DynamicFieldEncoding::Binary,
            bytes,
            version: 0,
        }
    }
}

/// Variable-size serialized fields for an entity's attached scripts.
///
/// `ManagedScriptStore` owns one value per scripted entity. Fixed-size fields
/// stay in each managed script entry's fixed buffer; this holds strings, lists,
/// arrays, dictionaries, sets, and other variable-size values.
#[derive(Debug, Clone, Default)]
pub struct DynamicScriptFields {
    scripts: HashMap<u64, HashMap<String, DynamicFieldValue>>,
    collection_indexes: HashMap<u64, HashMap<String, HashCollectionIndex>>,
}

impl DynamicScriptFields {
    pub fn is_empty(&self) -> bool {
        self.scripts.values().all(HashMap::is_empty)
    }

    pub fn get(&self, type_id: u64, field_name: &str) -> Option<&DynamicFieldValue> {
        self.scripts.get(&type_id)?.get(field_name)
    }

    pub fn iter_script(&self, type_id: u64) -> impl Iterator<Item = (&str, &DynamicFieldValue)> {
        self.scripts
            .get(&type_id)
            .into_iter()
            .flat_map(|fields| fields.iter())
            .map(|(name, value)| (name.as_str(), value))
    }

    /// The current change stamp of one dynamic field, or `None` when the script
    /// has no value stored for `field_name`. The FFI version probe reports the
    /// `None` case as the reserved `0` sentinel; every stored value carries a
    /// stamp of at least 1 because [`set`](Self::set) always assigns one.
    pub fn get_version(&self, type_id: u64, field_name: &str) -> Option<u64> {
        Some(self.scripts.get(&type_id)?.get(field_name)?.version)
    }

    pub fn set(&mut self, type_id: u64, field_name: String, mut value: DynamicFieldValue) {
        let remove_empty_index_map =
            if let Some(indexes) = self.collection_indexes.get_mut(&type_id) {
                indexes.remove(field_name.as_str());
                indexes.is_empty()
            } else {
                false
            };
        if remove_empty_index_map {
            self.collection_indexes.remove(&type_id);
        }
        value.version = next_dynamic_version();
        self.scripts
            .entry(type_id)
            .or_default()
            .insert(field_name, value);
    }

    pub fn set_batch(&mut self, type_id: u64, values: Vec<(String, DynamicFieldValue)>) {
        if values.is_empty() {
            return;
        }
        for (index, (field_name, _)) in values.iter().enumerate() {
            assert!(
                !values[..index]
                    .iter()
                    .any(|(previous, _)| previous == field_name),
                "dynamic field batch contains a duplicate field name"
            );
        }
        if !self.scripts.contains_key(&type_id) {
            self.scripts.reserve(1);
        }
        let remove_empty_index_map =
            if let Some(indexes) = self.collection_indexes.get_mut(&type_id) {
                for (field_name, _) in &values {
                    indexes.remove(field_name.as_str());
                }
                indexes.is_empty()
            } else {
                false
            };
        if remove_empty_index_map {
            self.collection_indexes.remove(&type_id);
        }

        let script = self.scripts.entry(type_id).or_default();
        script.reserve(values.len());
        for (field_name, mut value) in values {
            value.version = next_dynamic_version();
            script.insert(field_name, value);
        }
    }

    pub fn remove_script(&mut self, type_id: u64) {
        self.scripts.remove(&type_id);
        self.collection_indexes.remove(&type_id);
    }

    pub fn clone_script(&self, type_id: u64) -> Self {
        let mut cloned = Self::default();
        if let Some(fields) = self.scripts.get(&type_id) {
            cloned.scripts.insert(type_id, fields.clone());
        }
        if let Some(indexes) = self.collection_indexes.get(&type_id) {
            cloned.collection_indexes.insert(type_id, indexes.clone());
        }
        cloned
    }

    pub fn replace_script_from(&mut self, type_id: u64, mut staged: Self) {
        match staged.scripts.remove(&type_id) {
            Some(fields) => {
                self.scripts.insert(type_id, fields);
            }
            None => {
                self.scripts.remove(&type_id);
            }
        }
        match staged.collection_indexes.remove(&type_id) {
            Some(indexes) => {
                self.collection_indexes.insert(type_id, indexes);
            }
            None => {
                self.collection_indexes.remove(&type_id);
            }
        }
    }

    /// Number of unique entries in a non-null dictionary field.
    pub fn dictionary_count(
        &mut self,
        type_id: u64,
        field_name: &str,
        key_tag: u8,
        value_tag: u8,
    ) -> Result<usize, HashCollectionError> {
        let spec = HashCollectionSpec::Dictionary { key_tag, value_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        Ok(self.collection_index(type_id, field_name)?.entries.len())
    }

    /// Look up one already-encoded dictionary key and copy out its value bytes.
    pub fn dictionary_try_get(
        &mut self,
        type_id: u64,
        field_name: &str,
        key_tag: u8,
        value_tag: u8,
        key: &[u8],
    ) -> Result<Option<Vec<u8>>, HashCollectionError> {
        self.with_dictionary_value(type_id, field_name, key_tag, value_tag, key, |value| {
            value.map(<[u8]>::to_vec)
        })
    }

    pub fn with_dictionary_value<R>(
        &mut self,
        type_id: u64,
        field_name: &str,
        key_tag: u8,
        value_tag: u8,
        key: &[u8],
        callback: impl FnOnce(Option<&[u8]>) -> R,
    ) -> Result<R, HashCollectionError> {
        let spec = HashCollectionSpec::Dictionary { key_tag, value_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        let payload = self.collection_bytes(type_id, field_name)?;
        let index = self.collection_index(type_id, field_name)?;
        let value = match index.find(payload, key)? {
            Some(entry_index) => {
                let value = index.entries[entry_index]
                    .value
                    .as_ref()
                    .ok_or(HashCollectionError::MalformedPayload)?;
                Some(
                    payload
                        .get(value.start..value.end)
                        .ok_or(HashCollectionError::MalformedPayload)?,
                )
            }
            None => None,
        };
        Ok(callback(value))
    }

    /// Add a new key or replace an existing dictionary value. In add-only mode,
    /// an equal key returns [`DictionaryUpsertOutcome::AlreadyExists`] without
    /// changing the payload or its version.
    #[allow(clippy::too_many_arguments)]
    pub fn dictionary_upsert(
        &mut self,
        type_id: u64,
        field_name: &str,
        key_tag: u8,
        value_tag: u8,
        key: &[u8],
        value: &[u8],
        add_only: bool,
    ) -> Result<DictionaryUpsertOutcome, HashCollectionError> {
        let spec = HashCollectionSpec::Dictionary { key_tag, value_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        validate_standalone(value_tag, value, false)?;
        let existing = {
            let payload = self.collection_bytes(type_id, field_name)?;
            self.collection_index(type_id, field_name)?
                .find(payload, key)?
        };
        if existing.is_some() && add_only {
            return Ok(DictionaryUpsertOutcome::AlreadyExists);
        }

        let bytes = {
            let payload = self.collection_bytes(type_id, field_name)?;
            let index = self.collection_index(type_id, field_name)?;
            encode_dictionary_payload(
                payload,
                index,
                existing.map(|entry| (entry, value)),
                existing.is_none().then_some((key, value)),
                None,
            )?
        };
        self.replace_collection(type_id, field_name, bytes, spec)?;
        Ok(if existing.is_some() {
            DictionaryUpsertOutcome::Replaced
        } else {
            DictionaryUpsertOutcome::Inserted
        })
    }

    /// Remove an equal dictionary key. A missing key is a successful no-op and
    /// does not advance the field version.
    pub fn dictionary_remove(
        &mut self,
        type_id: u64,
        field_name: &str,
        key_tag: u8,
        value_tag: u8,
        key: &[u8],
    ) -> Result<bool, HashCollectionError> {
        let spec = HashCollectionSpec::Dictionary { key_tag, value_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        let existing = {
            let payload = self.collection_bytes(type_id, field_name)?;
            self.collection_index(type_id, field_name)?
                .find(payload, key)?
        };
        let Some(existing) = existing else {
            return Ok(false);
        };
        let bytes = {
            let payload = self.collection_bytes(type_id, field_name)?;
            let index = self.collection_index(type_id, field_name)?;
            encode_dictionary_payload(payload, index, None, None, Some(existing))?
        };
        self.replace_collection(type_id, field_name, bytes, spec)?;
        Ok(true)
    }

    /// Copy the key/value pair at an insertion-order index. Out of range is
    /// reported as `Ok(None)` so FFI callers can map it independently from a
    /// malformed payload.
    pub fn dictionary_entry(
        &mut self,
        type_id: u64,
        field_name: &str,
        key_tag: u8,
        value_tag: u8,
        entry_index: usize,
    ) -> Result<Option<DynamicDictionaryEntry>, HashCollectionError> {
        self.with_dictionary_entry(
            type_id,
            field_name,
            key_tag,
            value_tag,
            entry_index,
            |entry| entry.map(|(key, value)| (key.to_vec(), value.to_vec())),
        )
    }

    pub fn with_dictionary_entry<R>(
        &mut self,
        type_id: u64,
        field_name: &str,
        key_tag: u8,
        value_tag: u8,
        entry_index: usize,
        callback: impl FnOnce(Option<(&[u8], &[u8])>) -> R,
    ) -> Result<R, HashCollectionError> {
        let spec = HashCollectionSpec::Dictionary { key_tag, value_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        let payload = self.collection_bytes(type_id, field_name)?;
        let index = self.collection_index(type_id, field_name)?;
        let Some(entry) = index.entries.get(entry_index) else {
            return Ok(callback(None));
        };
        let value_range = entry
            .value
            .as_ref()
            .ok_or(HashCollectionError::MalformedPayload)?;
        let key = payload
            .get(entry.key.start..entry.key.end)
            .ok_or(HashCollectionError::MalformedPayload)?;
        let value = payload
            .get(value_range.start..value_range.end)
            .ok_or(HashCollectionError::MalformedPayload)?;
        Ok(callback(Some((key, value))))
    }

    /// Clear a dictionary while retaining a non-null empty collection. Clearing
    /// an already-empty dictionary is a no-op and does not restamp the field.
    pub fn dictionary_clear(
        &mut self,
        type_id: u64,
        field_name: &str,
        key_tag: u8,
        value_tag: u8,
    ) -> Result<bool, HashCollectionError> {
        let spec = HashCollectionSpec::Dictionary { key_tag, value_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        if self
            .collection_index(type_id, field_name)?
            .entries
            .is_empty()
        {
            return Ok(false);
        }
        self.replace_collection(type_id, field_name, 0i32.to_le_bytes().to_vec(), spec)?;
        Ok(true)
    }

    /// Number of unique elements in a non-null hash-set field.
    pub fn hash_set_count(
        &mut self,
        type_id: u64,
        field_name: &str,
        element_tag: u8,
    ) -> Result<usize, HashCollectionError> {
        let spec = HashCollectionSpec::Set { element_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        Ok(self.collection_index(type_id, field_name)?.entries.len())
    }

    pub fn hash_set_contains(
        &mut self,
        type_id: u64,
        field_name: &str,
        element_tag: u8,
        element: &[u8],
    ) -> Result<bool, HashCollectionError> {
        let spec = HashCollectionSpec::Set { element_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        let payload = self.collection_bytes(type_id, field_name)?;
        Ok(self
            .collection_index(type_id, field_name)?
            .find(payload, element)?
            .is_some())
    }

    /// Add an element, returning false for an equal existing element without a
    /// write or version change.
    pub fn hash_set_add(
        &mut self,
        type_id: u64,
        field_name: &str,
        element_tag: u8,
        element: &[u8],
    ) -> Result<bool, HashCollectionError> {
        let spec = HashCollectionSpec::Set { element_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        let existing = {
            let payload = self.collection_bytes(type_id, field_name)?;
            self.collection_index(type_id, field_name)?
                .find(payload, element)?
        };
        if existing.is_some() {
            return Ok(false);
        }
        let bytes = {
            let payload = self.collection_bytes(type_id, field_name)?;
            let index = self.collection_index(type_id, field_name)?;
            encode_set_payload(payload, index, Some(element), None)?
        };
        self.replace_collection(type_id, field_name, bytes, spec)?;
        Ok(true)
    }

    pub fn hash_set_remove(
        &mut self,
        type_id: u64,
        field_name: &str,
        element_tag: u8,
        element: &[u8],
    ) -> Result<bool, HashCollectionError> {
        let spec = HashCollectionSpec::Set { element_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        let existing = {
            let payload = self.collection_bytes(type_id, field_name)?;
            self.collection_index(type_id, field_name)?
                .find(payload, element)?
        };
        let Some(existing) = existing else {
            return Ok(false);
        };
        let bytes = {
            let payload = self.collection_bytes(type_id, field_name)?;
            let index = self.collection_index(type_id, field_name)?;
            encode_set_payload(payload, index, None, Some(existing))?
        };
        self.replace_collection(type_id, field_name, bytes, spec)?;
        Ok(true)
    }

    pub fn hash_set_element(
        &mut self,
        type_id: u64,
        field_name: &str,
        element_tag: u8,
        element_index: usize,
    ) -> Result<Option<Vec<u8>>, HashCollectionError> {
        self.with_hash_set_element(type_id, field_name, element_tag, element_index, |element| {
            element.map(<[u8]>::to_vec)
        })
    }

    pub fn with_hash_set_element<R>(
        &mut self,
        type_id: u64,
        field_name: &str,
        element_tag: u8,
        element_index: usize,
        callback: impl FnOnce(Option<&[u8]>) -> R,
    ) -> Result<R, HashCollectionError> {
        let spec = HashCollectionSpec::Set { element_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        let payload = self.collection_bytes(type_id, field_name)?;
        let index = self.collection_index(type_id, field_name)?;
        let Some(entry) = index.entries.get(element_index) else {
            return Ok(callback(None));
        };
        let element = payload
            .get(entry.key.start..entry.key.end)
            .ok_or(HashCollectionError::MalformedPayload)?;
        Ok(callback(Some(element)))
    }

    pub fn hash_set_clear(
        &mut self,
        type_id: u64,
        field_name: &str,
        element_tag: u8,
    ) -> Result<bool, HashCollectionError> {
        let spec = HashCollectionSpec::Set { element_tag };
        self.ensure_collection_index(type_id, field_name, spec)?;
        if self
            .collection_index(type_id, field_name)?
            .entries
            .is_empty()
        {
            return Ok(false);
        }
        self.replace_collection(type_id, field_name, 0i32.to_le_bytes().to_vec(), spec)?;
        Ok(true)
    }

    fn ensure_collection_index(
        &mut self,
        type_id: u64,
        field_name: &str,
        spec: HashCollectionSpec,
    ) -> Result<(), HashCollectionError> {
        if self
            .collection_indexes
            .get(&type_id)
            .and_then(|indexes| indexes.get(field_name))
            .is_some_and(|index| index.spec == spec)
        {
            return Ok(());
        }
        let value = self
            .scripts
            .get(&type_id)
            .and_then(|script| script.get(field_name))
            .ok_or(HashCollectionError::FieldNotFound)?;
        if value.encoding != DynamicFieldEncoding::Binary {
            return Err(HashCollectionError::WrongEncoding);
        }
        let index = build_hash_collection_index(&value.bytes, spec)?;
        self.collection_indexes
            .entry(type_id)
            .or_default()
            .insert(field_name.to_owned(), index);
        Ok(())
    }

    fn collection_index(
        &self,
        type_id: u64,
        field_name: &str,
    ) -> Result<&HashCollectionIndex, HashCollectionError> {
        self.collection_indexes
            .get(&type_id)
            .and_then(|indexes| indexes.get(field_name))
            .ok_or(HashCollectionError::MalformedPayload)
    }

    fn collection_bytes(
        &self,
        type_id: u64,
        field_name: &str,
    ) -> Result<&[u8], HashCollectionError> {
        self.get(type_id, field_name)
            .map(|value| value.bytes.as_slice())
            .ok_or(HashCollectionError::FieldNotFound)
    }

    fn replace_collection(
        &mut self,
        type_id: u64,
        field_name: &str,
        bytes: Vec<u8>,
        spec: HashCollectionSpec,
    ) -> Result<(), HashCollectionError> {
        self.set(
            type_id,
            field_name.to_owned(),
            DynamicFieldValue::binary(bytes),
        );
        self.ensure_collection_index(type_id, field_name, spec)
    }
}

fn encode_dictionary_payload(
    payload: &[u8],
    index: &HashCollectionIndex,
    replacement: Option<(usize, &[u8])>,
    append: Option<(&[u8], &[u8])>,
    remove: Option<usize>,
) -> Result<Vec<u8>, HashCollectionError> {
    let count = index
        .entries
        .len()
        .checked_add(usize::from(append.is_some()))
        .and_then(|count| count.checked_sub(usize::from(remove.is_some())))
        .and_then(|count| i32::try_from(count).ok())
        .ok_or(HashCollectionError::MalformedPayload)?;
    let mut bytes = Vec::with_capacity(payload.len());
    bytes.extend_from_slice(&count.to_le_bytes());
    for (entry_index, entry) in index.entries.iter().enumerate() {
        if remove == Some(entry_index) {
            continue;
        }
        bytes.extend_from_slice(
            payload
                .get(entry.key.clone())
                .ok_or(HashCollectionError::MalformedPayload)?,
        );
        if let Some((replacement_index, replacement)) = replacement {
            if replacement_index == entry_index {
                bytes.extend_from_slice(replacement);
                continue;
            }
        }
        let value = entry
            .value
            .clone()
            .ok_or(HashCollectionError::MalformedPayload)?;
        bytes.extend_from_slice(
            payload
                .get(value)
                .ok_or(HashCollectionError::MalformedPayload)?,
        );
    }
    if let Some((key, value)) = append {
        bytes.extend_from_slice(key);
        bytes.extend_from_slice(value);
    }
    Ok(bytes)
}

fn encode_set_payload(
    payload: &[u8],
    index: &HashCollectionIndex,
    append: Option<&[u8]>,
    remove: Option<usize>,
) -> Result<Vec<u8>, HashCollectionError> {
    let count = index
        .entries
        .len()
        .checked_add(usize::from(append.is_some()))
        .and_then(|count| count.checked_sub(usize::from(remove.is_some())))
        .and_then(|count| i32::try_from(count).ok())
        .ok_or(HashCollectionError::MalformedPayload)?;
    let mut bytes = Vec::with_capacity(payload.len());
    bytes.extend_from_slice(&count.to_le_bytes());
    for (entry_index, entry) in index.entries.iter().enumerate() {
        if remove == Some(entry_index) {
            continue;
        }
        bytes.extend_from_slice(
            payload
                .get(entry.key.clone())
                .ok_or(HashCollectionError::MalformedPayload)?,
        );
    }
    if let Some(element) = append {
        bytes.extend_from_slice(element);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_map::{
        DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_F32, DYNAMIC_TAG_I32,
        DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_VECTOR2, FIELD_TAG_NODE_REF,
    };

    fn dictionary_i32(entries: &[(i32, i32)]) -> Vec<u8> {
        let mut bytes = (entries.len() as i32).to_le_bytes().to_vec();
        for (key, value) in entries {
            bytes.extend_from_slice(&key.to_le_bytes());
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    fn set_f32(values: &[f32]) -> Vec<u8> {
        let mut bytes = (values.len() as i32).to_le_bytes().to_vec();
        for value in values {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    fn encoded_string(value: Option<&str>) -> Vec<u8> {
        let Some(value) = value else {
            return (-1i32).to_le_bytes().to_vec();
        };
        let mut bytes = (value.len() as i32).to_le_bytes().to_vec();
        bytes.extend_from_slice(value.as_bytes());
        bytes
    }

    #[test]
    fn set_assigns_a_nonzero_monotonic_stamp() {
        let mut fields = DynamicScriptFields::default();

        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![1]));
        let first = fields.get_version(7, "Name").expect("field is present");
        assert!(
            first >= 1,
            "stored fields must never carry the absent sentinel"
        );

        // A second write of the same field advances the stamp: an unchanged
        // managed cache must be able to observe the mutation as a stamp change.
        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![2]));
        let second = fields.get_version(7, "Name").expect("field is present");
        assert!(second > first, "each set must advance the change stamp");
    }

    #[test]
    fn get_version_is_none_for_an_absent_field() {
        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![1]));

        assert_eq!(fields.get_version(7, "Missing"), None);
        assert_eq!(fields.get_version(99, "Name"), None);
    }

    #[test]
    fn value_equality_ignores_the_change_stamp() {
        let mut a = DynamicFieldValue::binary(vec![1, 2, 3]);
        let mut b = DynamicFieldValue::binary(vec![1, 2, 3]);
        a.version = 1;
        b.version = 999;
        assert_eq!(a, b, "stamp is metadata, not part of value identity");

        b.bytes = vec![9];
        assert_ne!(a, b, "differing bytes are unequal regardless of stamp");
    }

    #[test]
    fn clone_preserves_stored_stamps() {
        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![1]));
        let version = fields.get_version(7, "Name").unwrap();

        let cloned = fields.clone();
        assert_eq!(cloned.get_version(7, "Name"), Some(version));
    }

    #[test]
    fn set_batch_updates_only_touched_fields_and_invalidates_their_indexes() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Lookup".into(),
            DynamicFieldValue::binary(dictionary_i32(&[(1, 10)])),
        );
        fields.set(7, "Tags".into(), DynamicFieldValue::binary(set_f32(&[1.0])));
        fields.set(8, "Other".into(), DynamicFieldValue::binary(vec![7; 4096]));
        assert_eq!(
            fields.dictionary_upsert(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &1i32.to_le_bytes(),
                &10i32.to_le_bytes(),
                true,
            ),
            Ok(DictionaryUpsertOutcome::AlreadyExists)
        );
        assert!(!fields
            .hash_set_add(7, "Tags", DYNAMIC_TAG_F32, &1.0f32.to_le_bytes())
            .unwrap());
        let other = fields.get(8, "Other").unwrap();
        let other_pointer = other.bytes.as_ptr();
        let other_version = other.version;
        let lookup_version = fields.get_version(7, "Lookup").unwrap();
        let tags_version = fields.get_version(7, "Tags").unwrap();

        fields.set_batch(
            7,
            vec![
                (
                    "Lookup".into(),
                    DynamicFieldValue::binary(dictionary_i32(&[(2, 20)])),
                ),
                ("Tags".into(), DynamicFieldValue::binary(set_f32(&[2.0]))),
            ],
        );

        assert!(fields.get_version(7, "Lookup").unwrap() > lookup_version);
        assert!(fields.get_version(7, "Tags").unwrap() > tags_version);
        assert!(fields.collection_indexes.get(&7).is_none());
        let other = fields.get(8, "Other").unwrap();
        assert_eq!(other.bytes.as_ptr(), other_pointer);
        assert_eq!(other.version, other_version);
    }

    #[test]
    fn set_batch_rejects_duplicate_names_before_mutation() {
        let mut fields = DynamicScriptFields::default();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fields.set_batch(
                7,
                vec![
                    ("Name".into(), DynamicFieldValue::binary(vec![1])),
                    ("Name".into(), DynamicFieldValue::binary(vec![2])),
                ],
            );
        }));
        assert!(result.is_err());
        assert!(fields.get(7, "Name").is_none());
    }

    #[test]
    fn dictionary_operations_are_indexed_ordered_and_restamped() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Lookup".into(),
            DynamicFieldValue::binary(dictionary_i32(&[(1, 10), (2, 20)])),
        );
        assert!(fields.collection_indexes.is_empty());
        let payload_start = fields.get(7, "Lookup").unwrap().bytes.as_ptr() as usize;

        assert_eq!(
            fields
                .dictionary_count(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32)
                .unwrap(),
            2
        );
        let index_entries = fields.collection_indexes[&7]["Lookup"].entries.as_ptr();
        assert_eq!(
            fields.get(7, "Lookup").unwrap().bytes.as_ptr() as usize,
            payload_start
        );
        assert_eq!(
            fields
                .dictionary_try_get(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &2i32.to_le_bytes(),
                )
                .unwrap(),
            Some(20i32.to_le_bytes().to_vec())
        );
        assert_eq!(
            fields
                .dictionary_entry(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32, 0)
                .unwrap(),
            Some((1i32.to_le_bytes().to_vec(), 10i32.to_le_bytes().to_vec()))
        );

        let value_start = fields
            .with_dictionary_value(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &2i32.to_le_bytes(),
                |value| value.unwrap().as_ptr() as usize,
            )
            .unwrap();
        assert_eq!(value_start, payload_start + 16);
        let (key_start, first_value_start) = fields
            .with_dictionary_entry(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32, 0, |entry| {
                let (key, value) = entry.unwrap();
                (key.as_ptr() as usize, value.as_ptr() as usize)
            })
            .unwrap();
        assert_eq!(key_start, payload_start + 4);
        assert_eq!(first_value_start, payload_start + 8);
        assert_eq!(
            fields.collection_indexes[&7]["Lookup"].entries.as_ptr(),
            index_entries
        );
        assert_eq!(
            fields.get(7, "Lookup").unwrap().bytes.as_ptr() as usize,
            payload_start
        );

        let initial_version = fields.get_version(7, "Lookup").unwrap();
        assert_eq!(
            fields
                .dictionary_upsert(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &1i32.to_le_bytes(),
                    &99i32.to_le_bytes(),
                    true,
                )
                .unwrap(),
            DictionaryUpsertOutcome::AlreadyExists
        );
        assert_eq!(fields.get_version(7, "Lookup"), Some(initial_version));
        assert_eq!(fields.collection_indexes.len(), 1);

        assert_eq!(
            fields
                .dictionary_upsert(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &1i32.to_le_bytes(),
                    &99i32.to_le_bytes(),
                    false,
                )
                .unwrap(),
            DictionaryUpsertOutcome::Replaced
        );
        let replaced_version = fields.get_version(7, "Lookup").unwrap();
        assert!(replaced_version > initial_version);
        assert_eq!(
            fields
                .dictionary_try_get(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &1i32.to_le_bytes(),
                )
                .unwrap(),
            Some(99i32.to_le_bytes().to_vec())
        );

        assert_eq!(
            fields
                .dictionary_upsert(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &3i32.to_le_bytes(),
                    &30i32.to_le_bytes(),
                    true,
                )
                .unwrap(),
            DictionaryUpsertOutcome::Inserted
        );
        assert_eq!(
            fields
                .dictionary_entry(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32, 2)
                .unwrap(),
            Some((3i32.to_le_bytes().to_vec(), 30i32.to_le_bytes().to_vec()))
        );

        let before_missing_remove = fields.get_version(7, "Lookup").unwrap();
        assert!(!fields
            .dictionary_remove(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &404i32.to_le_bytes(),
            )
            .unwrap());
        assert_eq!(fields.get_version(7, "Lookup"), Some(before_missing_remove));
        assert!(fields
            .dictionary_remove(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &2i32.to_le_bytes(),
            )
            .unwrap());
        assert!(fields
            .dictionary_clear(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32)
            .unwrap());
        let cleared_version = fields.get_version(7, "Lookup").unwrap();
        assert!(!fields
            .dictionary_clear(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32)
            .unwrap());
        assert_eq!(fields.get_version(7, "Lookup"), Some(cleared_version));
    }

    #[test]
    fn vector_dictionary_mutations_use_managed_float_equality() {
        fn vector2(x: f32, y: f32) -> Vec<u8> {
            [x, y].into_iter().flat_map(f32::to_le_bytes).collect()
        }

        fn quaternion(x: f32, y: f32, z: f32, w: f32) -> Vec<u8> {
            [x, y, z, w]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect()
        }

        let negative_zero_key = vector2(-0.0, 2.0);
        let positive_zero_key = vector2(0.0, 2.0);
        let original = quaternion(0.1, 0.2, 0.3, 0.9);
        let replacement = quaternion(9.0, 8.0, 7.0, 6.0);
        let mut payload = 1i32.to_le_bytes().to_vec();
        payload.extend_from_slice(&negative_zero_key);
        payload.extend_from_slice(&original);

        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Rotations".into(), DynamicFieldValue::binary(payload));
        assert_eq!(
            fields
                .dictionary_upsert(
                    7,
                    "Rotations",
                    DYNAMIC_TAG_VECTOR2,
                    DYNAMIC_TAG_QUATERNION,
                    &positive_zero_key,
                    &replacement,
                    false,
                )
                .unwrap(),
            DictionaryUpsertOutcome::Replaced
        );
        assert_eq!(
            fields
                .dictionary_try_get(
                    7,
                    "Rotations",
                    DYNAMIC_TAG_VECTOR2,
                    DYNAMIC_TAG_QUATERNION,
                    &negative_zero_key,
                )
                .unwrap(),
            Some(replacement.clone())
        );
        assert!(fields
            .dictionary_remove(
                7,
                "Rotations",
                DYNAMIC_TAG_VECTOR2,
                DYNAMIC_TAG_QUATERNION,
                &positive_zero_key,
            )
            .unwrap());
        assert_eq!(
            fields
                .dictionary_upsert(
                    7,
                    "Rotations",
                    DYNAMIC_TAG_VECTOR2,
                    DYNAMIC_TAG_QUATERNION,
                    &positive_zero_key,
                    &replacement,
                    true,
                )
                .unwrap(),
            DictionaryUpsertOutcome::Inserted
        );
    }

    #[test]
    fn hash_set_uses_managed_float_and_bool_equality() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Floats".into(),
            DynamicFieldValue::binary(set_f32(&[0.0, f32::from_bits(0x7fc0_0001)])),
        );
        assert!(fields
            .hash_set_contains(7, "Floats", DYNAMIC_TAG_F32, &(-0.0f32).to_le_bytes())
            .unwrap());
        assert!(fields
            .hash_set_contains(
                7,
                "Floats",
                DYNAMIC_TAG_F32,
                &f32::from_bits(0xffc0_1234).to_le_bytes(),
            )
            .unwrap());
        let version = fields.get_version(7, "Floats").unwrap();
        assert!(!fields
            .hash_set_add(7, "Floats", DYNAMIC_TAG_F32, &(-0.0f32).to_le_bytes())
            .unwrap());
        assert_eq!(fields.get_version(7, "Floats"), Some(version));

        fields.set(
            7,
            "Flags".into(),
            DynamicFieldValue::binary(vec![1, 0, 0, 0, 2]),
        );
        assert!(fields
            .hash_set_contains(7, "Flags", DYNAMIC_TAG_BOOL, &[1])
            .unwrap());
        assert_eq!(fields.hash_set_count(7, "Flags", DYNAMIC_TAG_BOOL), Ok(1));
    }

    #[test]
    fn string_set_distinguishes_null_empty_and_text() {
        let mut bytes = 3i32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&encoded_string(None));
        bytes.extend_from_slice(&encoded_string(Some("")));
        bytes.extend_from_slice(&encoded_string(Some("acacia")));
        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Tags".into(), DynamicFieldValue::binary(bytes));
        let payload_start = fields.get(7, "Tags").unwrap().bytes.as_ptr() as usize;

        assert_eq!(fields.hash_set_count(7, "Tags", DYNAMIC_TAG_STRING), Ok(3));
        let index_entries = fields.collection_indexes[&7]["Tags"].entries.as_ptr();
        assert!(fields
            .hash_set_contains(7, "Tags", DYNAMIC_TAG_STRING, &encoded_string(None))
            .unwrap());
        assert!(fields
            .hash_set_contains(7, "Tags", DYNAMIC_TAG_STRING, &encoded_string(Some("")))
            .unwrap());
        assert_eq!(
            fields
                .hash_set_element(7, "Tags", DYNAMIC_TAG_STRING, 2)
                .unwrap(),
            Some(encoded_string(Some("acacia")))
        );
        let element_start = fields
            .with_hash_set_element(7, "Tags", DYNAMIC_TAG_STRING, 2, |element| {
                element.unwrap().as_ptr() as usize
            })
            .unwrap();
        assert_eq!(element_start, payload_start + 12);
        assert_eq!(
            fields.collection_indexes[&7]["Tags"].entries.as_ptr(),
            index_entries
        );
        assert_eq!(
            fields.get(7, "Tags").unwrap().bytes.as_ptr() as usize,
            payload_start
        );
    }

    #[test]
    fn reference_set_uses_exact_guid_bytes() {
        let first = [1u8; 16];
        let second = [2u8; 16];
        let mut bytes = 1i32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&first);
        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Nodes".into(), DynamicFieldValue::binary(bytes));

        assert!(fields
            .hash_set_contains(7, "Nodes", FIELD_TAG_NODE_REF, &first)
            .unwrap());
        assert!(!fields
            .hash_set_contains(7, "Nodes", FIELD_TAG_NODE_REF, &second)
            .unwrap());
        assert!(fields
            .hash_set_add(7, "Nodes", FIELD_TAG_NODE_REF, &second)
            .unwrap());
    }

    #[test]
    fn duplicate_payloads_are_normalized_on_the_next_write() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Lookup".into(),
            DynamicFieldValue::binary(dictionary_i32(&[(1, 10), (1, 99)])),
        );
        assert_eq!(
            fields.dictionary_count(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32),
            Ok(1)
        );
        assert_eq!(
            fields
                .dictionary_try_get(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &1i32.to_le_bytes(),
                )
                .unwrap(),
            Some(99i32.to_le_bytes().to_vec())
        );
        fields
            .dictionary_upsert(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &2i32.to_le_bytes(),
                &20i32.to_le_bytes(),
                false,
            )
            .unwrap();
        assert_eq!(fields.get(7, "Lookup").unwrap().bytes.len(), 20);
        assert_eq!(
            &fields.get(7, "Lookup").unwrap().bytes[..4],
            &2i32.to_le_bytes()
        );
    }

    #[test]
    fn null_malformed_absent_and_invalid_element_are_distinct() {
        let mut fields = DynamicScriptFields::default();
        assert_eq!(
            fields.hash_set_count(7, "Missing", DYNAMIC_TAG_I32),
            Err(HashCollectionError::FieldNotFound)
        );
        fields.set(
            7,
            "Null".into(),
            DynamicFieldValue::binary((-1i32).to_le_bytes().to_vec()),
        );
        assert_eq!(
            fields.hash_set_count(7, "Null", DYNAMIC_TAG_I32),
            Err(HashCollectionError::NullCollection)
        );
        fields.set(
            7,
            "Broken".into(),
            DynamicFieldValue::binary(vec![1, 0, 0, 0, 1, 2]),
        );
        assert_eq!(
            fields.hash_set_count(7, "Broken", DYNAMIC_TAG_I32),
            Err(HashCollectionError::MalformedPayload)
        );
        fields.set(
            7,
            "Ints".into(),
            DynamicFieldValue::binary(0i32.to_le_bytes().to_vec()),
        );
        assert_eq!(
            fields.hash_set_add(7, "Ints", DYNAMIC_TAG_I32, &[1, 2]),
            Err(HashCollectionError::InvalidElement)
        );
        assert_eq!(
            fields.hash_set_count(7, "Ints", 200),
            Err(HashCollectionError::InvalidTag(200))
        );
    }

    #[test]
    fn generic_set_invalidates_the_lazy_index() {
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Lookup".into(),
            DynamicFieldValue::binary(dictionary_i32(&[(1, 10)])),
        );
        assert_eq!(
            fields.dictionary_upsert(
                7,
                "Lookup",
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
                &1i32.to_le_bytes(),
                &10i32.to_le_bytes(),
                true,
            ),
            Ok(DictionaryUpsertOutcome::AlreadyExists)
        );
        assert_eq!(fields.collection_indexes.len(), 1);

        fields.set(
            7,
            "Lookup".into(),
            DynamicFieldValue::binary(dictionary_i32(&[(2, 20), (3, 30)])),
        );
        assert!(fields.collection_indexes.is_empty());
        assert_eq!(
            fields.dictionary_count(7, "Lookup", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32),
            Ok(2)
        );
        assert_eq!(
            fields
                .dictionary_try_get(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_I32,
                    DYNAMIC_TAG_I32,
                    &1i32.to_le_bytes(),
                )
                .unwrap(),
            None
        );
    }

    #[test]
    fn clone_has_independent_payload_and_index_state() {
        let mut original = DynamicScriptFields::default();
        original.set(7, "Tags".into(), DynamicFieldValue::binary(set_f32(&[1.0])));
        original.hash_set_count(7, "Tags", DYNAMIC_TAG_F32).unwrap();
        let mut cloned = original.clone();

        assert!(cloned
            .hash_set_add(7, "Tags", DYNAMIC_TAG_F32, &2.0f32.to_le_bytes())
            .unwrap());
        assert_eq!(original.hash_set_count(7, "Tags", DYNAMIC_TAG_F32), Ok(1));
        assert_eq!(cloned.hash_set_count(7, "Tags", DYNAMIC_TAG_F32), Ok(2));
        assert!(!original
            .hash_set_contains(7, "Tags", DYNAMIC_TAG_F32, &2.0f32.to_le_bytes())
            .unwrap());

        original.remove_script(7);
        assert!(original.collection_indexes.is_empty());
        assert_eq!(cloned.hash_set_count(7, "Tags", DYNAMIC_TAG_F32), Ok(2));
    }

    #[test]
    fn replacing_one_staged_script_preserves_sibling_writes() {
        let mut live = DynamicScriptFields::default();
        live.set(7, "Tags".into(), DynamicFieldValue::binary(set_f32(&[1.0])));
        live.set(
            8,
            "Tags".into(),
            DynamicFieldValue::binary(set_f32(&[10.0])),
        );
        live.hash_set_count(7, "Tags", DYNAMIC_TAG_F32).unwrap();
        live.hash_set_count(8, "Tags", DYNAMIC_TAG_F32).unwrap();

        let mut staged = live.clone_script(7);
        assert!(staged.get(8, "Tags").is_none());
        assert!(staged
            .hash_set_add(7, "Tags", DYNAMIC_TAG_F32, &2.0f32.to_le_bytes())
            .unwrap());
        assert!(live
            .hash_set_add(8, "Tags", DYNAMIC_TAG_F32, &20.0f32.to_le_bytes())
            .unwrap());

        live.replace_script_from(7, staged);

        assert_eq!(live.hash_set_count(7, "Tags", DYNAMIC_TAG_F32), Ok(2));
        assert!(live
            .hash_set_contains(7, "Tags", DYNAMIC_TAG_F32, &2.0f32.to_le_bytes())
            .unwrap());
        assert_eq!(live.hash_set_count(8, "Tags", DYNAMIC_TAG_F32), Ok(2));
        assert!(live
            .hash_set_contains(8, "Tags", DYNAMIC_TAG_F32, &20.0f32.to_le_bytes())
            .unwrap());
    }

    #[test]
    fn aggregate_dictionary_and_set_mutations_use_self_delimited_exact_keys() {
        let aggregate = |body: &[u8]| {
            let mut bytes = (body.len() as i32).to_le_bytes().to_vec();
            bytes.extend_from_slice(body);
            bytes
        };
        let first = aggregate(&[1, 2, 3]);
        let second = aggregate(&[4, 5]);

        let mut dictionary = 1i32.to_le_bytes().to_vec();
        dictionary.extend_from_slice(&first);
        dictionary.extend_from_slice(&second);
        let mut fields = DynamicScriptFields::default();
        fields.set(
            7,
            "Lookup".to_owned(),
            DynamicFieldValue::binary(dictionary),
        );
        assert_eq!(
            fields
                .dictionary_try_get(
                    7,
                    "Lookup",
                    DYNAMIC_TAG_AGGREGATE,
                    DYNAMIC_TAG_AGGREGATE,
                    &first,
                )
                .unwrap(),
            Some(second.clone())
        );
        assert_eq!(
            fields.dictionary_upsert(
                7,
                "Lookup",
                DYNAMIC_TAG_AGGREGATE,
                DYNAMIC_TAG_AGGREGATE,
                &first,
                &first,
                false,
            ),
            Ok(DictionaryUpsertOutcome::Replaced)
        );

        let mut set = 1i32.to_le_bytes().to_vec();
        set.extend_from_slice(&first);
        fields.set(7, "Values".to_owned(), DynamicFieldValue::binary(set));
        assert_eq!(
            fields.hash_set_contains(7, "Values", DYNAMIC_TAG_AGGREGATE, &first),
            Ok(true)
        );
        assert_eq!(
            fields.hash_set_add(7, "Values", DYNAMIC_TAG_AGGREGATE, &first),
            Ok(false)
        );
        assert_eq!(
            fields.hash_set_add(7, "Values", DYNAMIC_TAG_AGGREGATE, &second),
            Ok(true)
        );
        assert_eq!(
            fields.hash_set_count(7, "Values", DYNAMIC_TAG_AGGREGATE),
            Ok(2)
        );
    }
}
