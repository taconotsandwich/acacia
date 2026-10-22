use super::InputResource;
use crate::rebind::codec::{self, InputOverrideIssue};
use crate::rebind::{BindingError, BindingOverrides};
use crate::InputUser;

impl InputResource {
    pub fn save_binding_overrides(
        &self,
        user: InputUser,
    ) -> Result<BindingOverrides, BindingError> {
        let mut snapshot = self.user(user)?.binding_overrides.saved_snapshot();
        let slots = self.binding_slots(user)?;
        let ambiguous = snapshot
            .entries()
            .filter_map(|(key, entry)| {
                let text = crate::rebind::overrides::saved_key(key, &entry.action_key);
                let count = slots
                    .iter()
                    .filter(|slot| {
                        self.action_key(slot.action()).is_some_and(|action| {
                            crate::rebind::overrides::saved_key(&slot.key, action) == text
                        })
                    })
                    .count();
                (count > 1).then(|| (key.clone(), text))
            })
            .collect::<Vec<_>>();
        for (key, text) in ambiguous {
            snapshot.remove(&key);
            if !snapshot.issues().iter().any(|issue| issue.key == text) {
                snapshot.push_issue(InputOverrideIssue {
                    key: text,
                    reason: "ambiguous persisted slot key".into(),
                });
            }
        }
        Ok(snapshot)
    }

    pub fn parse_binding_overrides(&self, source: &str) -> BindingOverrides {
        let (entries, issues) = codec::decode(source);
        let mut overrides = BindingOverrides::default();
        overrides.set_issues(issues);
        let slots = self.binding_slots(self.primary_user()).unwrap_or_default();
        for (key, path) in entries {
            let matches = slots
                .iter()
                .filter(|slot| {
                    self.action_key(slot.action()).is_some_and(|action| {
                        crate::rebind::overrides::saved_key(&slot.key, action) == key
                    })
                })
                .collect::<Vec<_>>();
            if let [slot] = matches.as_slice() {
                let action_key = self
                    .action_key(slot.action())
                    .expect("slot action is known");
                overrides.insert(slot.key.clone(), action_key.to_owned(), path);
            } else {
                let known_action = self
                    .action_maps
                    .maps
                    .values()
                    .flat_map(|map| map.actions.values())
                    .any(|action| key.starts_with(&format!("{}@", action.key)));
                overrides.push_issue(InputOverrideIssue {
                    key,
                    reason: if matches.len() > 1 {
                        "ambiguous slot key"
                    } else if known_action {
                        "unknown binding slot"
                    } else {
                        "unknown action key"
                    }
                    .into(),
                });
            }
        }
        overrides
    }

    pub fn load_binding_overrides(
        &mut self,
        user: InputUser,
        overrides: &BindingOverrides,
    ) -> Result<Vec<InputOverrideIssue>, BindingError> {
        self.user(user)?;
        let mut issues = overrides.issues().to_vec();
        for (key, entry) in overrides.entries() {
            let slot = crate::InputBindingSlot {
                user,
                key: key.clone(),
            };
            if self.action_key(key.action) != Some(entry.action_key.as_str())
                || !self.binding_is_valid(&slot)
            {
                issues.push(InputOverrideIssue {
                    key: crate::rebind::overrides::saved_key(key, &entry.action_key),
                    reason: "slot is no longer available".into(),
                });
                continue;
            }
            self.override_binding(&slot, &entry.path)?;
        }
        Ok(issues)
    }
}
