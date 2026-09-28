use super::{AudioEventDefinition, AudioEventId};
use crate::{AudioError, Fade};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum ConcurrencyRule {
    PreventNew,
    StopOldest,
    StopFarthestThenPreventNew,
    StopFarthestThenOldest,
    StopLowestPriority,
    /// Compare event volume, including inherited parent volume.
    StopQuietest,
    StopLowestPriorityThenPreventNew,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ConcurrencySettings {
    pub max_count: u32,
    pub rule: ConcurrencyRule,
    pub limit_to_owner: bool,
    pub retrigger_seconds: f32,
    pub steal_fade: Fade,
    #[serde(default)]
    pub ducking: super::ConcurrencyDucking,
}

impl ConcurrencySettings {
    pub fn validate(self) -> Result<(), AudioError> {
        if self.max_count == 0 || self.max_count > 4096 {
            return Err(invalid("concurrency count must be between 1 and 4096"));
        }
        if !self.retrigger_seconds.is_finite() || self.retrigger_seconds < 0.0 {
            return Err(invalid(
                "concurrency retrigger time must be finite and non-negative",
            ));
        }
        self.steal_fade.validate()?;
        self.ducking.validate()
    }
}

impl Default for ConcurrencySettings {
    fn default() -> Self {
        Self {
            max_count: 1,
            rule: ConcurrencyRule::PreventNew,
            limit_to_owner: false,
            retrigger_seconds: 0.0,
            steal_fade: Fade::NONE,
            ducking: Default::default(),
        }
    }
}

pub(crate) struct Member {
    pub definition: Arc<AudioEventDefinition>,
    pub owner: u64,
    pub order: u64,
    pub volume: f32,
    pub distance: f32,
}

#[derive(Clone)]
pub(crate) struct SharedConcurrency(Arc<Mutex<Concurrency>>);

impl SharedConcurrency {
    pub fn new(clock: Arc<crate::DspClock>) -> Self {
        Self(Arc::new(Mutex::new(Concurrency {
            clock,
            settings: HashMap::new(),
            members: BTreeMap::new(),
            forced_stops: HashMap::new(),
            history: HashMap::new(),
            next_order: 0,
            next_event: 1,
        })))
    }

    pub fn lock(&self) -> MutexGuard<'_, Concurrency> {
        self.0.lock().expect("audio concurrency registry")
    }

    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(crate) struct Concurrency {
    pub clock: Arc<crate::DspClock>,
    pub settings: HashMap<String, ConcurrencySettings>,
    pub members: BTreeMap<AudioEventId, Member>,
    pub forced_stops: HashMap<AudioEventId, Fade>,
    history: HashMap<(String, u64), u64>,
    next_order: u64,
    next_event: u32,
}

impl Concurrency {
    pub fn event_id(&mut self) -> Result<AudioEventId, AudioError> {
        let id = AudioEventId(self.next_event);
        self.next_event = self
            .next_event
            .checked_add(1)
            .ok_or_else(|| invalid("event IDs exhausted"))?;
        Ok(id)
    }

    pub fn rebase_clock(&mut self, previous: u64, previous_rate: u32, now: u64, rate: u32) {
        for deadline in self.history.values_mut() {
            let remaining = deadline.saturating_sub(previous) as f64 / f64::from(previous_rate);
            *deadline = now.saturating_add((remaining * f64::from(rate)).ceil() as u64);
        }
    }

    pub fn configure(
        &mut self,
        name: &str,
        settings: ConcurrencySettings,
    ) -> Result<(), AudioError> {
        validate_name(name)?;
        settings.validate()?;
        if self.settings.get(name) == Some(&settings) {
            return Ok(());
        }
        if self.members.values().any(|member| {
            member
                .definition
                .concurrency
                .iter()
                .any(|group| group == name)
        }) {
            return Err(invalid(
                "cannot change concurrency settings while the group is active",
            ));
        }
        if !self.settings.contains_key(name) && self.settings.len() >= 64 {
            return Err(invalid("at most 64 concurrency groups are supported"));
        }
        self.settings.insert(name.into(), settings);
        self.history.retain(|(group, _), _| group != name);
        Ok(())
    }

    pub fn settings(&self, name: &str) -> Option<ConcurrencySettings> {
        self.settings.get(name).copied()
    }

    pub fn remove(&mut self, name: &str) -> Result<(), AudioError> {
        if self.members.values().any(|member| {
            member
                .definition
                .concurrency
                .iter()
                .any(|group| group == name)
        }) {
            return Err(invalid("cannot remove an active concurrency group"));
        }
        self.settings
            .remove(name)
            .ok_or_else(|| invalid("unknown concurrency group"))?;
        self.history.retain(|(group, _), _| group != name);
        Ok(())
    }

    pub fn plan(
        &self,
        incoming: &Member,
        now: u64,
        rate: u32,
        mut victims: BTreeMap<AudioEventId, Fade>,
    ) -> Result<BTreeMap<AudioEventId, Fade>, AudioError> {
        let retained_history = self
            .history
            .values()
            .filter(|deadline| now < **deadline)
            .count();
        let mut added_history = 0;
        for name in &incoming.definition.concurrency {
            let settings = self
                .settings
                .get(name)
                .ok_or_else(|| invalid("unknown concurrency group"))?;
            let owner = if settings.limit_to_owner {
                incoming.owner
            } else {
                0
            };
            let wait = retrigger_frames(*settings, rate);
            if self
                .history
                .get(&(name.clone(), owner))
                .is_some_and(|deadline| now < *deadline)
            {
                return Err(invalid("concurrency retrigger delay has not elapsed"));
            }
            added_history += usize::from(wait > 0);
            let candidates: Vec<_> = self
                .members
                .iter()
                .filter(|(id, member)| {
                    !victims.contains_key(id)
                        && (!settings.limit_to_owner || member.owner == incoming.owner)
                        && member.definition.concurrency.contains(name)
                })
                .collect();
            if candidates.len() < settings.max_count as usize {
                continue;
            }
            let Some((id, _)) = select(&candidates, incoming, settings.rule) else {
                return Err(invalid("concurrency group rejected the new event"));
            };
            victims.insert(*id, settings.steal_fade);
        }
        if self.next_order == u64::MAX {
            return Err(invalid("concurrency admission order exhausted"));
        }
        if retained_history + added_history > 4096 {
            return Err(invalid("concurrency retrigger history is full"));
        }
        Ok(victims)
    }

    pub fn admit(
        &mut self,
        id: AudioEventId,
        mut member: Member,
        victims: &BTreeMap<AudioEventId, Fade>,
        now: u64,
        rate: u32,
    ) {
        for victim in victims.keys() {
            self.members.remove(victim);
        }
        self.history.retain(|_, deadline| now < *deadline);
        for name in &member.definition.concurrency {
            let settings = self.settings[name];
            if settings.retrigger_seconds > 0.0 {
                self.history.insert(
                    (
                        name.clone(),
                        if settings.limit_to_owner {
                            member.owner
                        } else {
                            0
                        },
                    ),
                    now.saturating_add(retrigger_frames(settings, rate)),
                );
            }
        }
        member.order = self.next_order;
        self.next_order += 1;
        self.members.insert(id, member);
    }
}

fn retrigger_frames(settings: ConcurrencySettings, rate: u32) -> u64 {
    (f64::from(settings.retrigger_seconds) * f64::from(rate)).ceil() as u64
}

fn select<'a>(
    candidates: &[(&'a AudioEventId, &'a Member)],
    incoming: &Member,
    rule: ConcurrencyRule,
) -> Option<(&'a AudioEventId, &'a Member)> {
    let oldest = |a: &(&AudioEventId, &Member), b: &(&AudioEventId, &Member)| {
        a.1.order.cmp(&b.1.order).then_with(|| a.0.cmp(b.0))
    };
    let selected = match rule {
        ConcurrencyRule::PreventNew => return None,
        ConcurrencyRule::StopOldest => candidates.iter().min_by(|a, b| oldest(a, b)),
        ConcurrencyRule::StopQuietest => candidates
            .iter()
            .min_by(|a, b| a.1.volume.total_cmp(&b.1.volume).then_with(|| oldest(a, b))),
        ConcurrencyRule::StopLowestPriority | ConcurrencyRule::StopLowestPriorityThenPreventNew => {
            candidates.iter().min_by(|a, b| {
                a.1.definition
                    .priority
                    .cmp(&b.1.definition.priority)
                    .then_with(|| oldest(a, b))
            })
        }
        ConcurrencyRule::StopFarthestThenOldest | ConcurrencyRule::StopFarthestThenPreventNew => {
            candidates.iter().min_by(|a, b| {
                b.1.distance
                    .total_cmp(&a.1.distance)
                    .then_with(|| oldest(a, b))
            })
        }
    }
    .copied()?;
    let reject = match rule {
        ConcurrencyRule::StopLowestPriority => {
            selected.1.definition.priority > incoming.definition.priority
        }
        ConcurrencyRule::StopLowestPriorityThenPreventNew => {
            selected.1.definition.priority >= incoming.definition.priority
        }
        ConcurrencyRule::StopFarthestThenOldest => selected.1.distance < incoming.distance,
        ConcurrencyRule::StopFarthestThenPreventNew => selected.1.distance <= incoming.distance,
        _ => false,
    };
    (!reject).then_some(selected)
}

pub(super) fn validate_name(name: &str) -> Result<(), AudioError> {
    if name.trim().is_empty() || name.len() > 256 {
        Err(invalid("concurrency names need 1 to 256 UTF-8 bytes"))
    } else {
        Ok(())
    }
}

fn invalid(message: &str) -> AudioError {
    AudioError::InvalidEvent(message.into())
}
