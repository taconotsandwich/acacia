use super::{RecordedDecision, RecordedPreparedVoice, transition_voice::BorrowedPreparedVoice};
use acacia_audio_mixer::command::VoiceTransitionStorageInternal;

use acacia_audio_mixer::{
    AudioCommand, TransitionLatePolicy,
    command::{TransitionBridge, VoiceTransition},
    event::transition_status::TransitionProgress,
};
use acacia_audio_voice::voice::group::GroupStart;

use acacia_audio_clock::Fade;
use acacia_audio_core::{AudioError, VoiceId};
use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedTransitionBridge {
    pub slot: usize,
    pub voice: VoiceId,
    pub remaining: u64,
    pub readiness: RecordedDecision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedTransition<V = Vec<RecordedPreparedVoice>, O = Vec<VoiceId>> {
    pub voices: V,
    pub old: O,
    pub at: u64,
    pub fade: Fade,
    pub late_policy: TransitionLatePolicy,
    pub overlap: bool,
    pub bridge: Option<RecordedTransitionBridge>,
    pub sample_rate: u32,
    pub readiness: RecordedDecision,
    pub cancellation: RecordedDecision,
    pub fade_commit: RecordedDecision,
    pub checkpoint: Option<checkpoint::RecordedTransitionCheckpoint>,
}

#[cfg(feature = "test-support")]
pub mod checkpoint;
#[cfg(not(feature = "test-support"))]
pub(crate) mod checkpoint;
pub use checkpoint::{RecordedTransitionBridgeState, RecordedTransitionCheckpoint};

pub(super) type BorrowedTransition<'a> = RecordedTransition<BorrowedVoices<'a>, &'a [VoiceId]>;

pub(super) struct BorrowedVoices<'a>(&'a VoiceTransition);

impl Serialize for BorrowedVoices<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.voices.len()))?;
        for voice in &self.0.voices {
            let voice = voice
                .as_ref()
                .and_then(BorrowedPreparedVoice::capture)
                .ok_or_else(|| serde::ser::Error::custom("transition voice cannot be captured"))?;
            sequence.serialize_element(&voice)?;
        }
        sequence.end()
    }
}

impl<'a> BorrowedTransition<'a> {
    test_access! {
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
            for voice in &group.voices {
                BorrowedPreparedVoice::capture(voice.as_ref()?)?;
            }
            Some(Self {
                voices: BorrowedVoices(group),
                old: &group.old,
                at: group.at,
                fade: group.fade,
                late_policy: group.late_policy,
                overlap: group.overlap,
                bridge,
                sample_rate: group.rate,
                readiness: Default::default(),
                cancellation: Default::default(),
                fade_commit: Default::default(),
                checkpoint: None,
            })
        }
    }
}
test_access! {

#[derive(Debug)]
pub(super) struct TransitionObserver {
    start: Arc<GroupStart>,
    bridge: Option<Arc<GroupStart>>,
    progress: Arc<TransitionProgress>,
    cursors: [u64; 4],
}
}

impl TransitionObserver {
    test_access! {
        pub(super) fn capture(group: &VoiceTransition) -> Self {
            let cursors = [
                group.start.readiness.capture_cursor(),
                group.progress.cancellation.capture_cursor(),
                group.progress.fade_commit.capture_cursor(),
                group
                    .bridge
                    .as_ref()
                    .map_or(0, |bridge| bridge.start.readiness.capture_cursor()),
            ];
            Self {
                start: Arc::clone(&group.start),
                bridge: group
                    .bridge
                    .as_ref()
                    .map(|bridge| Arc::clone(&bridge.start)),
                progress: Arc::clone(&group.progress),
                cursors,
            }
        }
    }

    pub(super) fn update(&self, recording: &mut RecordedTransition) {
        recording.readiness = self.start.readiness.recorded_since(self.cursors[0]);
        recording.cancellation = self.progress.cancellation.recorded_since(self.cursors[1]);
        recording.fade_commit = self.progress.fade_commit.recorded_since(self.cursors[2]);
        if let (Some(bridge), Some(observed)) = (&mut recording.bridge, &self.bridge) {
            bridge.readiness = observed.readiness.recorded_since(self.cursors[3]);
        }
    }
}

impl RecordedTransition {
    pub(super) fn prepare_rejected(
        self,
        rate: u32,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<AudioCommand, AudioError> {
        // Keep the original rejection path: a non-overlapping transition also
        // stops its outgoing voices. An empty replacement forces that same
        // mixer path without rebuilding the rejected resources.
        let storage = VoiceTransition::reserve(0, self.old.len(), memory)?;
        let start = Arc::new(GroupStart::new(Vec::new(), memory)?);
        Ok(AudioCommand::TransitionGroup(Box::new(VoiceTransition {
            _storage: storage,
            voices: Box::new([]),
            old: self.old.into_boxed_slice(),
            progress: Arc::new(TransitionProgress::new(
                Arc::clone(&start),
                self.at,
                memory,
            )?),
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
        })))
    }
    test_access! {

        pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
            if self.sample_rate != rate
                || self.voices.is_empty()
                || self.voices.len()
                    > acacia_audio_voice::voice::group::MAX_GROUP_VOICES + usize::from(self.bridge.is_some())
                || self.old.len()
                    > acacia_audio_voice::voice::group::MAX_GROUP_VOICES + usize::from(self.bridge.is_some())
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
                let departed = self
                    .checkpoint
                    .and_then(|state| state.bridge)
                    .is_some_and(|state| state.last_sample.is_some());
                if !self.overlap
                    || (departed && bridge.slot > self.voices.len())
                    || (!departed
                        && self
                            .voices
                            .get(bridge.slot)
                            .map(|voice| voice.playback.voice_id)
                            != Some(bridge.voice))
                    || !self.old.contains(&bridge.voice)
                {
                    return Err(super::replay::invalid(
                        "invalid recorded transition instrument",
                    ));
                }
            }
            if let Some(state) = self.checkpoint
                && (state.bridge.is_some() != self.bridge.is_some()
                    || state.bridge.is_some_and(|bridge| {
                        bridge.start == state.start
                            || (bridge.last_sample.is_none() && (bridge.running || bridge.fading))
                            || (bridge.fading
                                && self
                                    .bridge
                                    .as_ref()
                                    .is_some_and(|value| value.remaining != 0))
                            || (bridge.last_sample.is_some() && state.fade_at.is_some())
                    }))
            {
                return Err(super::replay::invalid(
                    "invalid transition checkpoint shape",
                ));
            }
            Ok(())
        }
    }

    pub(super) fn prepare(
        self,
        layout: &acacia_audio_core::SpeakerLayout,
        rate: u32,
        context: &mut super::graph_replay::ReplayContext,
    ) -> Result<AudioCommand, AudioError> {
        self.validate(rate)?;
        if self.checkpoint.is_some() {
            return Err(super::replay::invalid(
                "queued transition contains checkpoint history",
            ));
        }
        let start = Arc::new(GroupStart::replay_readiness(
            self.readiness,
            Arc::clone(&context.decision_failure),
            &context.graphs.memory,
        )?);
        let progress = Arc::new(TransitionProgress::replay(
            Arc::clone(&start),
            self.at
                .saturating_add(self.bridge.as_ref().map_or(0, |bridge| bridge.remaining)),
            self.cancellation,
            self.fade_commit,
            Arc::clone(&context.decision_failure),
            &context.graphs.memory,
        )?);
        let bridge = self
            .bridge
            .as_ref()
            .map(|bridge| {
                Ok::<_, AudioError>(Arc::new(GroupStart::replay_readiness(
                    bridge.readiness,
                    Arc::clone(&context.decision_failure),
                    &context.graphs.memory,
                )?))
            })
            .transpose()?;
        self.prepare_group(start, progress, bridge, layout, rate, context)
            .map(AudioCommand::TransitionGroup)
    }

    fn prepare_group(
        self,
        start: Arc<GroupStart>,
        progress: Arc<TransitionProgress>,
        bridge_start: Option<Arc<GroupStart>>,
        layout: &acacia_audio_core::SpeakerLayout,
        rate: u32,
        context: &mut super::graph_replay::ReplayContext,
    ) -> Result<Box<VoiceTransition>, AudioError> {
        let bridge_state = self.checkpoint.and_then(|state| state.bridge);
        let count = self.voices.len()
            + usize::from(bridge_state.is_some_and(|state| state.last_sample.is_some()));
        let storage = VoiceTransition::reserve(count, self.old.len(), &context.graphs.memory)?;
        let mut voices = Vec::with_capacity(count);
        for voice in self.voices {
            voices.push(Some(voice.prepare(layout, rate, context)?));
        }
        let bridge = self.bridge.map(|bridge| {
            if bridge_state.is_some_and(|state| state.last_sample.is_some()) {
                voices.insert(bridge.slot, None);
            }
            TransitionBridge {
                slot: bridge.slot,
                voice: bridge.voice,
                remaining: bridge.remaining,
                start: bridge_start.expect("validated bridge gate"),
                last_sample: bridge_state.and_then(|state| state.last_sample),
                running: bridge_state.is_some_and(|state| state.running),
                fading: bridge_state.is_some_and(|state| state.fading),
            }
        });
        Ok(Box::new(VoiceTransition {
            _storage: storage,
            voices: voices.into_boxed_slice(),
            old: self.old.into_boxed_slice(),
            start,
            progress,
            at: self.at,
            fade_at: self.checkpoint.and_then(|state| state.fade_at),
            fade_ready: self.checkpoint.is_some_and(|state| state.fade_ready),
            fade: self.fade,
            late_policy: self.late_policy,
            overlap: self.overlap,
            bridge,
            rate,
            stopping: self.checkpoint.is_some_and(|state| state.stopping),
        }))
    }
}
