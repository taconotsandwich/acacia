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

}
