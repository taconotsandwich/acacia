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

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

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
        let previous = core::mem::take(&mut self.scripts);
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
#[path = "tests/script_quarantine/mod.rs"]
mod tests;
