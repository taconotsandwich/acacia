use std::collections::{BTreeMap, HashMap};
use std::io;

use crate::field_map::QuarantinedScript;

use super::FieldMapResource;
use super::loading::invalid_registration;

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

    /// Split one runtime registration set into the types paired metadata
    /// accepts and the ones it refuses.
    ///
    /// Only a set that contradicts itself -- one script name or type ID staged
    /// twice -- fails as a whole, because no single script owns that failure.
    /// Every other mismatch belongs to exactly one script and is returned for
    /// quarantine, so the rest of the set still registers.
    pub fn triage_runtime_registrations<'a>(
        &self,
        registrations: impl IntoIterator<Item = (&'a str, u64, u64)>,
    ) -> io::Result<Vec<QuarantinedScript>> {
        let mut staged_names = BTreeMap::new();
        let mut staged_ids = HashMap::new();
        for (name, type_id, layout_fingerprint) in registrations {
            if let Some(previous) = staged_names.insert(name, (type_id, layout_fingerprint)) {
                return Err(invalid_registration(format!(
                    "runtime registers script name {name:?} more than once ({:#018x}/{:#018x} and {type_id:#018x}/{layout_fingerprint:#018x})",
                    previous.0, previous.1
                )));
            }
            if let Some(previous) = staged_ids.insert(type_id, (name, layout_fingerprint)) {
                return Err(invalid_registration(format!(
                    "runtime registers script type ID {type_id:#018x} for both {:?} ({:#018x}) and {name:?} ({layout_fingerprint:#018x})",
                    previous.0, previous.1
                )));
            }
        }

        Ok(staged_names
            .into_iter()
            .filter_map(|(name, (type_id, layout_fingerprint))| {
                self.validate_canonical_registration(name, type_id, layout_fingerprint)
                    .err()
                    .map(|error| QuarantinedScript::new(name, error.to_string()))
            })
            .collect())
    }

    pub(super) fn seal_canonical_names(&mut self) {
        self.canonical_names_sealed = true;
    }
}
