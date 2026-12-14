use crate::field_map::{HashCollectionError, HashCollectionSpec};

use super::DynamicScriptFields;
use super::encoding::encode_set_payload;

impl DynamicScriptFields {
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
            self.collection_index(type_id, field_name)?.find(payload, element)?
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
            self.collection_index(type_id, field_name)?.find(payload, element)?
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
        if self.collection_index(type_id, field_name)?.entries.is_empty() {
            return Ok(false);
        }
        self.replace_collection(type_id, field_name, 0i32.to_le_bytes().to_vec(), spec)?;
        Ok(true)
    }
}
