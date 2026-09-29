use super::{RecordedDecision, RecordedPreparedVoice, transition_voice::BorrowedPreparedVoice};
use crate::{
    AudioCommand, AudioError, Fade, TransitionLatePolicy, VoiceId,
    command::{TransitionBridge, VoiceTransition},
    event::transition_status::TransitionProgress,
    voice::group::GroupStart,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedTransitionBridge {
    pub slot: usize,
    pub voice: VoiceId,
    pub remaining: u64,
    pub readiness: RecordedDecision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedTransition<P = RecordedPreparedVoice> {
    pub voices: Vec<P>,
    pub old: Vec<VoiceId>,
    pub at: u64,
    pub fade: Fade,
    pub late_policy: TransitionLatePolicy,
    pub overlap: bool,
    pub bridge: Option<RecordedTransitionBridge>,
    pub sample_rate: u32,
    pub readiness: RecordedDecision,
    pub cancellation: RecordedDecision,
    pub fade_commit: RecordedDecision,
}

pub(super) type BorrowedTransition<'a> = RecordedTransition<BorrowedPreparedVoice<'a>>;

impl<'a> BorrowedTransition<'a> {
    pub(super) fn capture(command: &'a AudioCommand) -> Option<Self> {
        let AudioCommand::TransitionGroup(group) = command else {
            return None;
        };
        if group.fade_at.is_some() || group.fade_ready || group.stopping {
            return None;
        }
        let bridge = match &group.bridge {
            None => None,
            Some(bridge) => {
                if bridge.last_sample.is_some() || bridge.running || bridge.fading {
                    return None;
                }
                Some(RecordedTransitionBridge {
                    slot: bridge.slot,
                    voice: bridge.voice,
                    remaining: bridge.remaining,
                    readiness: Default::default(),
                })
            }
        };
        Some(Self {
            voices: group
                .voices
                .iter()
                .map(|voice| BorrowedPreparedVoice::capture(voice.as_ref()?))
                .collect::<Option<_>>()?,
            old: group.old.to_vec(),
            at: group.at,
            fade: group.fade,
            late_policy: group.late_policy,
            overlap: group.overlap,
            bridge,
            sample_rate: group.rate,
            readiness: Default::default(),
            cancellation: Default::default(),
            fade_commit: Default::default(),
        })
    }
}

pub(super) struct TransitionObserver {
    start: Arc<GroupStart>,
    bridge: Option<Arc<GroupStart>>,
    progress: Arc<TransitionProgress>,
}

impl TransitionObserver {
    pub(super) fn capture(group: &VoiceTransition) -> Self {
        group.start.readiness.enable();
        if let Some(bridge) = &group.bridge {
            bridge.start.readiness.enable();
        }
        group.progress.cancellation.enable();
        group.progress.fade_commit.enable();
        Self {
            start: Arc::clone(&group.start),
            bridge: group
                .bridge
                .as_ref()
                .map(|bridge| Arc::clone(&bridge.start)),
            progress: Arc::clone(&group.progress),
        }
    }

    pub(super) fn update(&self, recording: &mut RecordedTransition) {
        recording.readiness = self.start.readiness.recorded();
        recording.cancellation = self.progress.cancellation.recorded();
        recording.fade_commit = self.progress.fade_commit.recorded();
        if let (Some(bridge), Some(observed)) = (&mut recording.bridge, &self.bridge) {
            bridge.readiness = observed.readiness.recorded();
        }
    }
}

impl RecordedTransition {
    pub(super) fn prepare_rejected(self, rate: u32) -> AudioCommand {
        // Keep the original rejection path: a non-overlapping transition also
        // stops its outgoing voices. An empty replacement forces that same
        // mixer path without rebuilding the rejected resources.
        let start = Arc::new(GroupStart::new(Vec::new()));
        AudioCommand::TransitionGroup(Box::new(VoiceTransition {
            voices: Box::new([]),
            old: self.old.into_boxed_slice(),
            progress: Arc::new(TransitionProgress::new(Arc::clone(&start), self.at)),
            start,
            at: self.at,
            fade_at: None,
            fade_ready: false,
            fade: Fade::NONE,
            late_policy: self.late_policy,
            overlap: self.overlap,
            bridge: None,
            rate,
            stopping: false,
        }))
    }

    pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
        if self.sample_rate != rate
            || self.voices.is_empty()
            || self.voices.len()
                > crate::command::MAX_GROUP_VOICES + usize::from(self.bridge.is_some())
            || self.old.len()
                > crate::command::MAX_GROUP_VOICES + usize::from(self.bridge.is_some())
        {
            return Err(super::replay::invalid("invalid recorded transition shape"));
        }
        self.fade.validate()?;
        self.readiness.validate()?;
        self.cancellation.validate()?;
        self.fade_commit.validate()?;
        for voice in &self.voices {
            voice.validate(rate)?;
        }
        if let Some(bridge) = &self.bridge {
            bridge.readiness.validate()?;
            if !self.overlap
                || self
                    .voices
                    .get(bridge.slot)
                    .map(|voice| voice.playback.voice_id)
                    != Some(bridge.voice)
                || !self.old.contains(&bridge.voice)
            {
                return Err(super::replay::invalid(
                    "invalid recorded transition instrument",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn prepare(
        self,
        layout: &crate::SpeakerLayout,
        rate: u32,
        context: &mut super::graph_replay::ReplayContext,
    ) -> Result<AudioCommand, AudioError> {
        self.validate(rate)?;
        let start = Arc::new(GroupStart::replay_readiness(
            self.readiness,
            Arc::clone(&context.decision_failure),
        )?);
        let progress = Arc::new(TransitionProgress::replay(
            Arc::clone(&start),
            self.at
                .saturating_add(self.bridge.as_ref().map_or(0, |bridge| bridge.remaining)),
            self.cancellation,
            self.fade_commit,
            Arc::clone(&context.decision_failure),
        )?);
        let bridge = self
            .bridge
            .map(|bridge| {
                Ok::<_, AudioError>(TransitionBridge {
                    slot: bridge.slot,
                    voice: bridge.voice,
                    remaining: bridge.remaining,
                    start: Arc::new(GroupStart::replay_readiness(
                        bridge.readiness,
                        Arc::clone(&context.decision_failure),
                    )?),
                    last_sample: None,
                    running: false,
                    fading: false,
                })
            })
            .transpose()?;
        let voices = self
            .voices
            .into_iter()
            .map(|voice| voice.prepare(layout, rate, context).map(Some))
            .collect::<Result<Box<[_]>, _>>()?;
        Ok(AudioCommand::TransitionGroup(Box::new(VoiceTransition {
            voices,
            old: self.old.into_boxed_slice(),
            start,
            progress,
            at: self.at,
            fade_at: None,
            fade_ready: false,
            fade: self.fade,
            late_policy: self.late_policy,
            overlap: self.overlap,
            bridge,
            rate,
            stopping: false,
        })))
    }
}
