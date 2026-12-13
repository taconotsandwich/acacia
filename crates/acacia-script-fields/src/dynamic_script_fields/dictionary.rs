use crate::field_map::{DictionaryUpsertOutcome, HashCollectionError, HashCollectionSpec, validate_standalone};

use super::encoding::encode_dictionary_payload;
use super::{DynamicDictionaryEntry, DynamicScriptFields};

impl DynamicScriptFields {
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
            self.collection_index(type_id, field_name)?.find(payload, key)?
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
            self.collection_index(type_id, field_name)?.find(payload, key)?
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
        self.with_dictionary_entry(type_id, field_name, key_tag, value_tag, entry_index, |entry| {
            entry.map(|(key, value)| (key.to_vec(), value.to_vec()))
        })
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
        let value_range = entry.value.as_ref().ok_or(HashCollectionError::MalformedPayload)?;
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
        if self.collection_index(type_id, field_name)?.entries.is_empty() {
            return Ok(false);
        }
        self.replace_collection(type_id, field_name, 0i32.to_le_bytes().to_vec(), spec)?;
        Ok(true)
    }
}
