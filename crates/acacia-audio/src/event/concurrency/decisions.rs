use super::{AdmissionUndo, Concurrency, ConcurrencyPlayback, ConcurrencyRule};
use crate::{AudioError, AudioNotice, Fade};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ConcurrencyDecisionKind {
    Rejected,
    Stolen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ConcurrencyScope {
    Group,
    Event,
    Engine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ConcurrencyReason {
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
pub struct ConcurrencyDecision {
    pub kind: ConcurrencyDecisionKind,
    /// Rejected playback is an attempted allocation, not an active voice handle.
    pub playback: ConcurrencyPlayback,
    pub replacement: Option<ConcurrencyPlayback>,
    pub owner: u64,
    pub scope: ConcurrencyScope,
    pub name: String,
    pub reason: ConcurrencyReason,
    pub rule: Option<ConcurrencyRule>,
    pub dsp_sample: u64,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConcurrencyDiagnostics {
    pub rejected: u64,
    pub stolen: u64,
    /// Overflow across the independent Rust and managed notice queues.
    pub dropped_notices: u64,
}

pub(crate) struct DecisionCause {
    pub scope: ConcurrencyScope,
    pub name: String,
    pub reason: ConcurrencyReason,
    pub rule: Option<ConcurrencyRule>,
}

pub(crate) struct PlannedStop {
    pub fade: Fade,
    pub cause: Option<DecisionCause>,
}

pub(crate) struct Rejection {
    pub cause: DecisionCause,
    pub message: &'static str,
}

impl Rejection {
    pub fn group(
        name: &str,
        rule: Option<ConcurrencyRule>,
        reason: ConcurrencyReason,
        message: &'static str,
    ) -> Self {
        Self {
            cause: DecisionCause {
                scope: ConcurrencyScope::Group,
                name: name.into(),
                reason,
                rule,
            },
            message,
        }
    }

    pub fn engine(reason: ConcurrencyReason, message: &'static str) -> Self {
        Self {
            cause: DecisionCause {
                scope: ConcurrencyScope::Engine,
                name: String::new(),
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
        id: ConcurrencyPlayback,
        owner: u64,
        rejection: Rejection,
    ) -> AudioError {
        self.rejected = self.rejected.saturating_add(1);
        self.decisions
            .push(AudioNotice::ConcurrencyDecision(ConcurrencyDecision {
                kind: ConcurrencyDecisionKind::Rejected,
                playback: id,
                replacement: None,
                owner,
                scope: rejection.cause.scope,
                name: rejection.cause.name,
                reason: rejection.cause.reason,
                rule: rejection.cause.rule,
                dsp_sample: self.clock.current_samples(),
                sample_rate: self.clock.sample_rate(),
            }));
        AudioError::InvalidEvent(rejection.message.into())
    }

    pub fn commit(
        &mut self,
        undo: AdmissionUndo,
        victims: &BTreeMap<ConcurrencyPlayback, PlannedStop>,
    ) {
        for (id, member) in undo.victims {
            let Some(cause) = victims.get(&id).and_then(|stop| stop.cause.as_ref()) else {
                continue;
            };
            self.stolen = self.stolen.saturating_add(1);
            self.decisions
                .push(AudioNotice::ConcurrencyDecision(ConcurrencyDecision {
                    kind: ConcurrencyDecisionKind::Stolen,
                    playback: id,
                    replacement: Some(undo.id),
                    owner: member.owner,
                    scope: cause.scope,
                    name: cause.name.clone(),
                    reason: cause.reason,
                    rule: cause.rule,
                    dsp_sample: self.clock.current_samples(),
                    sample_rate: self.clock.sample_rate(),
                }));
        }
    }
}

impl crate::AudioState {
    pub fn concurrency_diagnostics(&self) -> ConcurrencyDiagnostics {
        self.concurrency.lock().diagnostics()
    }

    /// Drain engine-wide concurrency decisions. The event update drains the same
    /// Rust queue into ECS; managed delivery has its own independent queue.
    pub fn drain_concurrency_notices(&mut self) -> impl Iterator<Item = ConcurrencyDecision> {
        self.concurrency
            .lock()
            .decisions
            .drain_rust()
            .map(|notice| match notice {
                AudioNotice::ConcurrencyDecision(decision) => decision,
                _ => unreachable!("concurrency decision queue"),
            })
            .collect::<Vec<_>>()
            .into_iter()
    }
}
