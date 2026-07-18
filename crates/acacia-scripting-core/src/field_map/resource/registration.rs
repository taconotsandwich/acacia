impl FieldMapResource {
    /// Require manifest name/type rows to match the paired field map exactly.
    pub fn validate_canonical_registrations<'a>(
        &self,
        registrations: impl IntoIterator<Item = (&'a str, u64)>,
    ) -> io::Result<()> {
        let mut actual_names = HashMap::new();
        let mut actual_ids = HashMap::new();
        for (name, type_id) in registrations {
            if let Some(previous) = actual_names.insert(name, type_id) {
                return Err(invalid_registration(format!(
                    "manifest registers script name {name:?} more than once ({previous:#018x} and {type_id:#018x})"
                )));
            }
            if let Some(previous) = actual_ids.insert(type_id, name) {
                return Err(invalid_registration(format!(
                    "manifest registers script type ID {type_id:#018x} for both {previous:?} and {name:?}"
                )));
            }
        }

        if actual_names.len() != self.name_to_id.len() {
            return Err(invalid_registration(format!(
                "manifest registers {} canonical script types, but paired metadata contains {}",
                actual_names.len(),
                self.name_to_id.len()
            )));
        }
        for (name, expected_id) in &self.name_to_id {
            match actual_names.get(name.as_str()) {
                Some(actual_id) if actual_id == expected_id => {}
                Some(actual_id) => {
                    return Err(invalid_registration(format!(
                        "manifest script {name:?} uses type ID {actual_id:#018x}, but paired metadata requires {expected_id:#018x}"
                    )));
                }
                None => {
                    return Err(invalid_registration(format!(
                        "manifest is missing canonical script registration {name:?} ({expected_id:#018x})"
                    )));
                }
            }
        }
        Ok(())
    }

    /// Require one runtime registration set to match paired v1 names, type IDs,
    /// and shipped layout fingerprints exactly.
    pub fn validate_runtime_registrations<'a>(
        &self,
        registrations: impl IntoIterator<Item = (&'a str, u64, u64)>,
    ) -> io::Result<()> {
        let mut actual_names = HashMap::new();
        let mut actual_ids = HashMap::new();
        for (name, type_id, layout_fingerprint) in registrations {
            if layout_fingerprint == 0 {
                return Err(invalid_registration(format!(
                    "runtime script {name:?} ({type_id:#018x}) uses reserved layout fingerprint zero"
                )));
            }
            if let Some(previous) = actual_names.insert(name, (type_id, layout_fingerprint)) {
                return Err(invalid_registration(format!(
                    "runtime registers script name {name:?} more than once ({:#018x}/{:#018x} and {type_id:#018x}/{layout_fingerprint:#018x})",
                    previous.0, previous.1
                )));
            }
            if let Some(previous) = actual_ids.insert(type_id, (name, layout_fingerprint)) {
                return Err(invalid_registration(format!(
                    "runtime registers script type ID {type_id:#018x} for both {:?} ({:#018x}) and {name:?} ({layout_fingerprint:#018x})",
                    previous.0, previous.1
                )));
            }
        }

        if actual_names.len() != self.name_to_id.len() {
            return Err(invalid_registration(format!(
                "runtime registers {} canonical script types, but paired metadata contains {}",
                actual_names.len(),
                self.name_to_id.len()
            )));
        }
        for (name, expected_id) in &self.name_to_id {
            let expected_fingerprint = self
                .entries
                .get(expected_id)
                .map(|entry| entry.layout_fingerprint)
                .ok_or_else(|| {
                    invalid_registration(format!(
                        "paired metadata has no field-map entry for script {name:?} ({expected_id:#018x})"
                    ))
                })?;
            match actual_names.get(name.as_str()) {
                Some((actual_id, actual_fingerprint)) if actual_id == expected_id => {
                    if *actual_fingerprint != expected_fingerprint {
                        return Err(invalid_registration(format!(
                            "runtime script {name:?} uses layout fingerprint {actual_fingerprint:#018x}, but paired metadata requires {expected_fingerprint:#018x}"
                        )));
                    }
                }
                Some((actual_id, _)) => {
                    return Err(invalid_registration(format!(
                        "runtime script {name:?} uses type ID {actual_id:#018x}, but paired metadata requires {expected_id:#018x}"
                    )));
                }
                None => {
                    return Err(invalid_registration(format!(
                        "runtime is missing canonical script registration {name:?} ({expected_id:#018x})"
                    )));
                }
            }
        }
        Ok(())
    }

    fn seal_canonical_names(&mut self) {
        self.canonical_names_sealed = true;
    }
}
