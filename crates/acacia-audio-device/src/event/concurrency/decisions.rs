use super::{AdmissionUndo, AudioConcurrencyPlayback, Concurrency};
use crate::notices::{EngineQueueNotice, PendingNotice};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, table::Table};
use acacia_audio_mixer::event::concurrency::AudioConcurrencyRule;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioConcurrencyDecisionKind {
    Rejected,
    Stolen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioConcurrencyScope {
    Group,
    Event,
    Engine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioConcurrencyReason {
    CountLimit,
    RetriggerDelay,
    ProtectedMembers,
    Priority,
    Distance,
    UnknownGroup,
    EventLimit,
    HistoryCapacity,
    AdmissionCapacity,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct AudioConcurrencyDecision {
    pub kind: AudioConcurrencyDecisionKind,
    /// Rejected playback is an attempted allocation, not an active voice handle.
    pub playback: AudioConcurrencyPlayback,
    pub replacement: Option<AudioConcurrencyPlayback>,
    /// The game object the playback belongs to.
    pub owner: Option<acacia_audio_core::AudioOwnerId>,
    pub scope: AudioConcurrencyScope,
    pub name: String,
    pub reason: AudioConcurrencyReason,
    pub rule: Option<AudioConcurrencyRule>,
    pub dsp_sample: u64,
    pub sample_rate: u32,
}

impl AudioConcurrencyDecision {
    pub fn new(
        kind: AudioConcurrencyDecisionKind,
        playback: AudioConcurrencyPlayback,
        scope: AudioConcurrencyScope,
        name: impl Into<String>,
        reason: AudioConcurrencyReason,
        dsp_sample: u64,
        sample_rate: u32,
    ) -> Self {
        Self {
            kind,
            playback,
            scope,
            name: name.into(),
            reason,
            dsp_sample,
            sample_rate,
            replacement: None,
            owner: None,
            rule: None,
        }
    }

    /// Replaces [`Self::replacement`].
    pub fn with_replacement(mut self, replacement: AudioConcurrencyPlayback) -> Self {
        self.replacement = Some(replacement);
        self
    }

    /// Replaces [`Self::owner`].
    pub fn with_owner(mut self, owner: acacia_audio_core::AudioOwnerId) -> Self {
        self.owner = Some(owner);
        self
    }

    /// Replaces [`Self::rule`].
    pub fn with_rule(mut self, rule: AudioConcurrencyRule) -> Self {
        self.rule = Some(rule);
        self
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConcurrencyDiagnostics {
    pub rejected: u64,
    pub stolen: u64,
    /// Overflow across the independent Rust and managed notice queues.
    pub dropped_notices: u64,
}

pub struct DecisionCause<N = String> {
    pub scope: AudioConcurrencyScope,
    pub name: N,
    pub reason: AudioConcurrencyReason,
    pub rule: Option<AudioConcurrencyRule>,
}

pub struct PlannedStop {
    pub fade: AudioFade,
    pub cause: Option<DecisionCause>,
    _name: Option<MemoryReservation>,
}

pub type Victims = Table<AudioConcurrencyPlayback, PlannedStop>;

pub enum PlanError<'a> {
    Rejected(Rejection<'a>),
    Admission(AudioError),
}

impl<'a> From<Rejection<'a>> for PlanError<'a> {
    fn from(error: Rejection<'a>) -> Self {
        Self::Rejected(error)
    }
}
impl From<AudioError> for PlanError<'_> {
    fn from(error: AudioError) -> Self {
        Self::Admission(error)
    }
}

impl Concurrency {
    pub fn plan_stop(
        &self,
        victims: &mut Victims,
        id: AudioConcurrencyPlayback,
        fade: AudioFade,
        cause: Option<DecisionCause<&str>>,
    ) -> Result<(), AudioError> {
        let storage = cause
            .as_ref()
            .map(|cause| {
                self.memory
                    .reserve(acacia_audio_core::AudioMemoryCategory::Dsp, cause.name.len() as u64)
            })
            .transpose()?;
        let insertion = victims.prepare_insert(&id, &self.memory)?;
        let cause = cause.map(|cause| DecisionCause {
            scope: cause.scope,
            name: cause.name.to_owned(),
            reason: cause.reason,
            rule: cause.rule,
        });
        insertion.commit(std::iter::once((
            id,
            PlannedStop {
                fade,
                cause,
                _name: storage,
            },
        )));
        Ok(())
    }
}

pub struct Rejection<'a> {
    pub cause: DecisionCause<&'a str>,
    pub message: &'static str,
}

impl<'a> Rejection<'a> {
    pub fn group(
        name: &'a str,
        rule: Option<AudioConcurrencyRule>,
        reason: AudioConcurrencyReason,
        message: &'static str,
    ) -> Self {
        Self {
            cause: DecisionCause {
                scope: AudioConcurrencyScope::Group,
                name,
                reason,
                rule,
            },
            message,
        }
    }

    pub fn engine(reason: AudioConcurrencyReason, message: &'static str) -> Self {
        Self {
            cause: DecisionCause {
                scope: AudioConcurrencyScope::Engine,
                name: "",
                reason,
                rule: None,
            },
            message,
        }
    }
}

impl Concurrency {
    pub fn diagnostics(&self) -> ConcurrencyDiagnostics {
        ConcurrencyDiagnostics {
            rejected: self.rejected,
            stolen: self.stolen,
            dropped_notices: self.decisions.dropped(),
        }
    }

    pub fn reject(
        &mut self,
        id: AudioConcurrencyPlayback,
        owner: Option<acacia_audio_core::AudioOwnerId>,
        rejection: Rejection<'_>,
    ) -> AudioError {
        self.rejected = self.rejected.saturating_add(1);
        self.decisions.push_concurrency(
            AudioConcurrencyDecision {
                kind: AudioConcurrencyDecisionKind::Rejected,
                playback: id,
                replacement: None,
                owner,
                scope: rejection.cause.scope,
                name: String::new(),
                reason: rejection.cause.reason,
                rule: rejection.cause.rule,
                dsp_sample: self.clock.current_samples(),
                sample_rate: self.clock.sample_rate(),
            },
            rejection.cause.name,
        );
        AudioError::InvalidEvent(rejection.message.into())
    }

    pub fn commit(&mut self, undo: AdmissionUndo, victims: &Victims) {
        for (id, member) in undo.victims {
            let Some(cause) = victims.get(&id).and_then(|stop| stop.cause.as_ref()) else {
                continue;
            };
            self.stolen = self.stolen.saturating_add(1);
            self.decisions.push_concurrency(
                AudioConcurrencyDecision {
                    kind: AudioConcurrencyDecisionKind::Stolen,
                    playback: id,
                    replacement: Some(undo.id),
                    owner: member.owner,
                    scope: cause.scope,
                    name: String::new(),
                    reason: cause.reason,
                    rule: cause.rule,
                    dsp_sample: self.clock.current_samples(),
                    sample_rate: self.clock.sample_rate(),
                },
                &cause.name,
            );
        }
    }
}

impl crate::AudioState {
    pub fn concurrency_diagnostics(&self) -> ConcurrencyDiagnostics {
        self.concurrency.lock().diagnostics()
    }

    /// Drain engine-wide concurrency decisions from the unified DSP bridge queue.
    pub fn drain_concurrency_notices(&mut self) -> impl Iterator<Item = AudioConcurrencyDecision> {
        self.concurrency
            .lock()
            .decisions
            .drain()
            .map(|notice| match notice {
                PendingNotice::ConcurrencyDecision(decision) => decision,
                _ => unreachable!("concurrency decision queue"),
            })
            .collect::<Vec<_>>()
            .into_iter()
    }

    /// Drain engine-wide concurrency decisions into the unified [`acacia_events::EngineEventQueue`].
    pub fn flush_concurrency_to_engine_queue(&mut self, queue: &mut acacia_events::EngineEventQueue) -> usize {
        let mut count = 0;
        for decision in self.drain_concurrency_notices() {
            if decision.publish(queue) {
                count += 1;
            }
        }
        count
    }
}
