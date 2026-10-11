mod decisions;
use super::{AudioEventDefinition, AudioEventId};
use crate::{AudioError, Fade, VoiceId, VoiceMonitor};
pub use decisions::{
    ConcurrencyDecision, ConcurrencyDecisionKind, ConcurrencyDiagnostics, ConcurrencyReason,
    ConcurrencyScope,
};
pub(crate) use decisions::{DecisionCause, PlannedStop, Rejection};
#[cfg(feature = "ffi")]
pub(crate) const MAX_POLLED_DECISIONS: usize = 2 * super::notices::MAX_PENDING_NOTICES;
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
    /// Compare playback volume, including inherited parent volume for events.
    StopQuietest,
    StopLowestPriorityThenPreventNew,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConcurrencyOptions {
    pub groups: Vec<String>,
    pub owner: u64,
    /// Exclude this voice from group and engine-capacity stealing. It still
    /// counts toward limits, may become virtual, and can be stopped explicitly.
    pub protected: bool,
}

impl ConcurrencyOptions {
    pub fn validate(&self) -> Result<(), AudioError> {
        if self.groups.len() > 8 {
            return Err(invalid("at most eight concurrency groups are supported"));
        }
        for (index, name) in self.groups.iter().enumerate() {
            validate_name(name)?;
            if self.groups[..index].contains(name) {
                return Err(invalid("duplicate concurrency group"));
            }
        }
        Ok(())
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConcurrencyPlayback {
    Event(AudioEventId),
    Voice(VoiceId),
}

pub(crate) enum MemberSource {
    Event(Arc<AudioEventDefinition>),
    Voice(ConcurrencyOptions),
}

pub(crate) struct Member {
    pub source: MemberSource,
    pub owner: u64,
    pub order: u64,
    pub priority: u8,
    pub volume: f32,
    pub distance: f32,
    pub position: Option<glam::Vec3>,
    pub listeners: crate::ListenerSelection,
    pub protected: bool,
    pub monitor: Option<VoiceMonitor>,
}

impl Member {
    pub fn groups(&self) -> &[String] {
        match &self.source {
            MemberSource::Event(definition) => &definition.concurrency,
            MemberSource::Voice(options) => &options.groups,
        }
    }

    pub fn event_name(&self) -> Option<&str> {
        match &self.source {
            MemberSource::Event(definition) => Some(&definition.name),
            MemberSource::Voice(_) => None,
        }
    }
}

#[derive(Clone)]
pub(crate) struct SharedConcurrency(Arc<Mutex<Concurrency>>);

impl SharedConcurrency {
    pub fn new(
        clock: Arc<crate::DspClock>,
        memory: &crate::AudioMemory,
    ) -> Result<Self, AudioError> {
        let decisions = super::notices::Notices::new(memory)?;
        #[cfg(feature = "ffi")]
        let polled_decisions = {
            let mut values = crate::memory::vector::DspVec::retaining_capacity();
            let growth = values.prepare_growth(MAX_POLLED_DECISIONS, memory)?;
            values.commit_growth(growth);
            values
        };
        Ok(Self(Arc::new(Mutex::new(Concurrency {
            clock,
            settings: HashMap::new(),
            members: BTreeMap::new(),
            forced_stops: BTreeMap::new(),
            history: HashMap::new(),
            next_order: 0,
            next_event: 1,
            decisions,
            rejected: 0,
            stolen: 0,
            #[cfg(feature = "ffi")]
            polled_decisions,
            listeners: Default::default(),
        }))))
    }

    pub fn lock(&self) -> MutexGuard<'_, Concurrency> {
        self.0.lock().expect("audio concurrency registry")
    }

    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(crate) struct Concurrency {
    pub decisions: super::notices::Notices,
    pub rejected: u64,
    pub stolen: u64,
    #[cfg(feature = "ffi")]
    pub polled_decisions: crate::memory::vector::DspVec<ConcurrencyDecision>,
    pub clock: Arc<crate::DspClock>,
    pub listeners: crate::ListenerSet,
    pub settings: HashMap<String, ConcurrencySettings>,
    pub members: BTreeMap<ConcurrencyPlayback, Member>,
    pub forced_stops: BTreeMap<ConcurrencyPlayback, Fade>,
    history: HashMap<(String, u64), u64>,
    next_order: u64,
    next_event: u32,
}

pub(crate) struct AdmissionUndo {
    id: ConcurrencyPlayback,
    order: u64,
    victims: Vec<(ConcurrencyPlayback, Member)>,
    history: Vec<((String, u64), Option<u64>)>,
}

impl Concurrency {
    pub fn set_listener(
        &mut self,
        index: usize,
        listener: Option<crate::AudioListener>,
    ) -> Result<(), AudioError> {
        self.listeners.set(index, listener)?;
        self.refresh_distances();
        Ok(())
    }

    pub fn reset_listeners(&mut self) {
        self.listeners = Default::default();
        self.refresh_distances();
    }

    fn refresh_distances(&mut self) {
        for member in self.members.values_mut() {
            member.distance = member.position.map_or(0.0, |source| {
                self.listeners.select(member.listeners, source).distance()
            });
        }
    }

    pub fn prune_finished(&mut self) {
        self.members.retain(|_, member| {
            member
                .monitor
                .as_ref()
                .is_none_or(|monitor| !monitor.read().state.is_terminal())
        });
    }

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
        self.prune_finished();
        if self.settings.get(name) == Some(&settings) {
            return Ok(());
        }
        if self
            .members
            .values()
            .any(|member| member.groups().iter().any(|group| group == name))
        {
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
        self.prune_finished();
        if self
            .members
            .values()
            .any(|member| member.groups().iter().any(|group| group == name))
        {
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
        mut victims: BTreeMap<ConcurrencyPlayback, PlannedStop>,
    ) -> Result<BTreeMap<ConcurrencyPlayback, PlannedStop>, Rejection> {
        let retained_history = self
            .history
            .values()
            .filter(|deadline| now < **deadline)
            .count();
        let mut added_history = 0;
        for name in incoming.groups() {
            let settings = self.settings.get(name).ok_or_else(|| {
                Rejection::group(
                    name,
                    None,
                    ConcurrencyReason::UnknownGroup,
                    "unknown concurrency group",
                )
            })?;
            let reject =
                |reason, message| Rejection::group(name, Some(settings.rule), reason, message);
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
                return Err(reject(
                    ConcurrencyReason::RetriggerDelay,
                    "concurrency retrigger delay has not elapsed",
                ));
            }
            added_history += usize::from(wait > 0);
            let candidates: Vec<_> = self
                .members
                .iter()
                .filter(|(id, member)| {
                    !victims.contains_key(id)
                        && (!settings.limit_to_owner || member.owner == incoming.owner)
                        && member.groups().contains(name)
                })
                .collect();
            if candidates.len() < settings.max_count as usize {
                continue;
            }
            let Some((id, _)) = select(&candidates, incoming, settings.rule) else {
                let reason = if settings.rule == ConcurrencyRule::PreventNew {
                    ConcurrencyReason::CountLimit
                } else if candidates.iter().all(|(_, member)| member.protected) {
                    ConcurrencyReason::ProtectedMembers
                } else if matches!(
                    settings.rule,
                    ConcurrencyRule::StopLowestPriority
                        | ConcurrencyRule::StopLowestPriorityThenPreventNew
                ) {
                    ConcurrencyReason::Priority
                } else {
                    ConcurrencyReason::Distance
                };
                return Err(reject(
                    reason,
                    "concurrency group rejected the new playback",
                ));
            };
            victims.insert(
                *id,
                PlannedStop {
                    fade: settings.steal_fade,
                    cause: Some(DecisionCause {
                        scope: ConcurrencyScope::Group,
                        name: name.clone(),
                        reason: ConcurrencyReason::CountLimit,
                        rule: Some(settings.rule),
                    }),
                },
            );
        }
        if self.next_order == u64::MAX {
            return Err(Rejection::engine(
                ConcurrencyReason::AdmissionCapacity,
                "concurrency admission order exhausted",
            ));
        }
        if retained_history + added_history > 4096 {
            return Err(Rejection::engine(
                ConcurrencyReason::HistoryCapacity,
                "concurrency retrigger history is full",
            ));
        }
        Ok(victims)
    }

    pub fn admit(
        &mut self,
        id: ConcurrencyPlayback,
        mut member: Member,
        victims: &BTreeMap<ConcurrencyPlayback, PlannedStop>,
        now: u64,
        rate: u32,
    ) -> AdmissionUndo {
        let mut undo = AdmissionUndo {
            id,
            order: self.next_order,
            victims: victims
                .keys()
                .filter_map(|id| self.members.remove(id).map(|member| (*id, member)))
                .collect(),
            history: Vec::new(),
        };
        self.history.retain(|_, deadline| now < *deadline);
        for name in member.groups() {
            let settings = self.settings[name];
            if settings.retrigger_seconds > 0.0 {
                let key = (
                    name.clone(),
                    if settings.limit_to_owner {
                        member.owner
                    } else {
                        0
                    },
                );
                let previous = self.history.insert(
                    key.clone(),
                    now.saturating_add(retrigger_frames(settings, rate)),
                );
                undo.history.push((key, previous));
            }
        }
        member.order = self.next_order;
        self.next_order += 1;
        self.members.insert(id, member);
        undo
    }

    pub fn rollback(&mut self, undo: AdmissionUndo) {
        self.members.remove(&undo.id);
        self.members.extend(undo.victims);
        self.next_order = undo.order;
        for (key, previous) in undo.history {
            if let Some(previous) = previous {
                self.history.insert(key, previous);
            } else {
                self.history.remove(&key);
            }
        }
    }
}

fn retrigger_frames(settings: ConcurrencySettings, rate: u32) -> u64 {
    (f64::from(settings.retrigger_seconds) * f64::from(rate)).ceil() as u64
}

fn select<'a>(
    candidates: &[(&'a ConcurrencyPlayback, &'a Member)],
    incoming: &Member,
    rule: ConcurrencyRule,
) -> Option<(&'a ConcurrencyPlayback, &'a Member)> {
    let oldest = |a: &(&ConcurrencyPlayback, &Member), b: &(&ConcurrencyPlayback, &Member)| {
        a.1.order.cmp(&b.1.order).then_with(|| a.0.cmp(b.0))
    };
    let candidates: Vec<_> = candidates
        .iter()
        .copied()
        .filter(|(_, member)| !member.protected)
        .collect();
    let selected =
        match rule {
            ConcurrencyRule::PreventNew => return None,
            ConcurrencyRule::StopOldest => candidates.iter().min_by(|a, b| oldest(a, b)),
            ConcurrencyRule::StopQuietest => candidates
                .iter()
                .min_by(|a, b| a.1.volume.total_cmp(&b.1.volume).then_with(|| oldest(a, b))),
            ConcurrencyRule::StopLowestPriority
            | ConcurrencyRule::StopLowestPriorityThenPreventNew => candidates
                .iter()
                .min_by(|a, b| a.1.priority.cmp(&b.1.priority).then_with(|| oldest(a, b))),
            ConcurrencyRule::StopFarthestThenOldest
            | ConcurrencyRule::StopFarthestThenPreventNew => candidates.iter().min_by(|a, b| {
                b.1.distance
                    .total_cmp(&a.1.distance)
                    .then_with(|| oldest(a, b))
            }),
        }
        .copied()?;
    let reject = match rule {
        ConcurrencyRule::StopLowestPriority => selected.1.priority > incoming.priority,
        ConcurrencyRule::StopLowestPriorityThenPreventNew => {
            selected.1.priority >= incoming.priority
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
