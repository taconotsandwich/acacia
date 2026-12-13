use crate::field_map::{HashCollectionError, HashCollectionIndex, HashCollectionSpec, build_hash_collection_index};

use super::{DynamicFieldEncoding, DynamicFieldValue, DynamicScriptFields};

impl DynamicScriptFields {
    pub(super) fn ensure_collection_index(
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

    pub(super) fn collection_index(
        &self,
        type_id: u64,
        field_name: &str,
    ) -> Result<&HashCollectionIndex, HashCollectionError> {
        self.collection_indexes
            .get(&type_id)
            .and_then(|indexes| indexes.get(field_name))
            .ok_or(HashCollectionError::MalformedPayload)
    }

    pub(super) fn collection_bytes(&self, type_id: u64, field_name: &str) -> Result<&[u8], HashCollectionError> {
        self.get(type_id, field_name)
            .map(|value| value.bytes.as_slice())
            .ok_or(HashCollectionError::FieldNotFound)
    }

    pub(super) fn replace_collection(
        &mut self,
        type_id: u64,
        field_name: &str,
        bytes: Vec<u8>,
        spec: HashCollectionSpec,
    ) -> Result<(), HashCollectionError> {
        self.set(type_id, field_name.to_owned(), DynamicFieldValue::binary(bytes));
        self.ensure_collection_index(type_id, field_name, spec)
    }
}
