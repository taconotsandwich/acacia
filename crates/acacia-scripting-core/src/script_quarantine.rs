//! Script types a registration commit refused to register.
//!
//! Managed script registration is decided per type, not all-or-nothing. A
//! script whose registered identity contradicts the paired script metadata is
//! quarantined: it is left unregistered and reported once, while every other
//! script in the same set commits and runs. Its authored data is untouched, so
//! the reload that repairs the mismatch picks it up again.
//!
//! Quarantine is not the neutralized `ScriptSlot` placeholder: a placeholder is
//! a live attachment with no managed instance behind it, while a quarantined
//! type has no runtime registration at all.

use std::collections::BTreeMap;

/// One refused script type, carrying the validation text that refused it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuarantinedScript {
    pub name: String,
    pub reason: String,
}

impl QuarantinedScript {
    pub fn new(name: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            reason: reason.into(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct QuarantineRecord {
    reason: String,
    reported: bool,
}

/// The quarantined subset of the committed managed registration set, keyed by
/// script name so a caller holding only an authored name can ask why a script
/// is missing at runtime.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ScriptQuarantine {
    scripts: BTreeMap<String, QuarantineRecord>,
}

impl ScriptQuarantine {
    /// Replace the recorded set with the one a fresh commit produced. A script
    /// quarantined again for the same reason keeps its reported state, so a
    /// repeated commit of an unchanged set stays silent.
    pub fn replace(&mut self, scripts: impl IntoIterator<Item = QuarantinedScript>) {
        let previous = std::mem::take(&mut self.scripts);
        for script in scripts {
            let reported = previous
                .get(&script.name)
                .is_some_and(|record| record.reported && record.reason == script.reason);
            self.scripts.insert(
                script.name,
                QuarantineRecord {
                    reason: script.reason,
                    reported,
                },
            );
        }
    }

    /// Return every entry not reported yet and mark it reported, so a caller
    /// reports one warning per newly quarantined script.
    pub fn take_unreported(&mut self) -> Vec<QuarantinedScript> {
        let mut unreported = Vec::new();
        for (name, record) in &mut self.scripts {
            if record.reported {
                continue;
            }
            record.reported = true;
            unreported.push(QuarantinedScript::new(name.clone(), record.reason.clone()));
        }
        unreported
    }

    pub fn reason(&self, name: &str) -> Option<&str> {
        self.scripts.get(name).map(|record| record.reason.as_str())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.scripts.contains_key(name)
    }

    /// Iterate quarantined `(name, reason)` pairs in script-name order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.scripts
            .iter()
            .map(|(name, record)| (name.as_str(), record.reason.as_str()))
    }

    pub fn len(&self) -> usize {
        self.scripts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.scripts.is_empty()
    }
}

impl acacia_ecs::resource::Resource for ScriptQuarantine {}

#[cfg(test)]
mod tests {
    use super::*;

    fn quarantine(scripts: &[(&str, &str)]) -> ScriptQuarantine {
        let mut quarantine = ScriptQuarantine::default();
        quarantine.replace(
            scripts
                .iter()
                .map(|(name, reason)| QuarantinedScript::new(*name, *reason)),
        );
        quarantine
    }

    #[test]
    fn replace_records_every_script_with_its_reason_in_name_order() {
        let quarantine = quarantine(&[
            ("Game.Second", "layout fingerprint mismatch"),
            ("Game.First", "absent from the paired behavior manifest"),
        ]);

        assert_eq!(quarantine.len(), 2);
        assert!(quarantine.contains("Game.First"));
        assert_eq!(
            quarantine.reason("Game.Second"),
            Some("layout fingerprint mismatch")
        );
        assert_eq!(quarantine.reason("Game.Registered"), None);
        assert_eq!(
            quarantine.iter().collect::<Vec<_>>(),
            vec![
                ("Game.First", "absent from the paired behavior manifest"),
                ("Game.Second", "layout fingerprint mismatch"),
            ]
        );
    }

    #[test]
    fn an_unchanged_quarantine_is_reported_exactly_once() {
        let mut quarantine = quarantine(&[("Game.Broken", "layout fingerprint mismatch")]);

        assert_eq!(
            quarantine.take_unreported(),
            vec![QuarantinedScript::new(
                "Game.Broken",
                "layout fingerprint mismatch"
            )]
        );
        assert!(quarantine.take_unreported().is_empty());

        quarantine.replace([QuarantinedScript::new(
            "Game.Broken",
            "layout fingerprint mismatch",
        )]);
        assert!(quarantine.take_unreported().is_empty());
    }

    #[test]
    fn a_changed_reason_or_a_new_script_reports_again() {
        let mut quarantine = quarantine(&[("Game.Broken", "layout fingerprint mismatch")]);
        assert_eq!(quarantine.take_unreported().len(), 1);

        quarantine.replace([
            QuarantinedScript::new("Game.Broken", "type ID mismatch"),
            QuarantinedScript::new("Game.Other", "layout fingerprint mismatch"),
        ]);

        assert_eq!(
            quarantine.take_unreported(),
            vec![
                QuarantinedScript::new("Game.Broken", "type ID mismatch"),
                QuarantinedScript::new("Game.Other", "layout fingerprint mismatch"),
            ]
        );
    }

    #[test]
    fn replace_drops_scripts_a_later_commit_accepted() {
        let mut quarantine = quarantine(&[("Game.Broken", "layout fingerprint mismatch")]);

        quarantine.replace([]);

        assert!(quarantine.is_empty());
        assert!(!quarantine.contains("Game.Broken"));
        assert!(quarantine.take_unreported().is_empty());
    }
}
