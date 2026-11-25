use super::*;
use acacia_audio_mixer::event::transition_status::RecordedTransitionProgress;
use serde::{Serializer, ser::SerializeSeq};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RecordedTransitionBridgeState {
    pub start: u64,
    pub last_sample: Option<u64>,
    pub running: bool,
    pub fading: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RecordedTransitionCheckpoint {
    pub start: u64,
    pub progress: RecordedTransitionProgress,
    pub fade_at: Option<u64>,
    pub fade_ready: bool,
    pub stopping: bool,
    pub bridge: Option<RecordedTransitionBridgeState>,
}

pub(crate) struct Pending<'a>(pub &'a VoiceTransition);

impl Serialize for Pending<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let group = self.0;
        RecordedTransition {
            voices: Voices(group),
            old: group.old.as_ref(),
            at: group.at,
            fade: group.fade,
            late_policy: group.late_policy,
            overlap: group.overlap,
            bridge: group
                .bridge
                .as_ref()
                .map(|bridge| RecordedTransitionBridge {
                    slot: bridge.slot,
                    voice: bridge.voice,
                    remaining: bridge.remaining,
                    readiness: Default::default(),
                }),
            sample_rate: group.rate,
            readiness: Default::default(),
            cancellation: Default::default(),
            fade_commit: Default::default(),
            checkpoint: Some(RecordedTransitionCheckpoint {
                start: group.start.id,
                progress: group.progress.checkpoint(),
                fade_at: group.fade_at,
                fade_ready: group.fade_ready,
                stopping: group.stopping,
                bridge: group
                    .bridge
                    .as_ref()
                    .map(|bridge| RecordedTransitionBridgeState {
                        start: bridge.start.id,
                        last_sample: bridge.last_sample,
                        running: bridge.running,
                        fading: bridge.fading,
                    }),
            }),
        }
        .serialize(serializer)
    }
}

struct Voices<'a>(&'a VoiceTransition);
impl Serialize for Voices<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence =
            serializer.serialize_seq(Some(self.0.voices.iter().flatten().count()))?;
        for voice in self.0.voices.iter().flatten() {
            let voice = BorrowedPreparedVoice::capture(voice)
                .ok_or_else(|| serde::ser::Error::custom("transition voice cannot be captured"))?;
            sequence.serialize_element(&voice.without_checkpoint_payloads())?;
        }
        sequence.end()
    }
}

impl RecordedTransition {
    pub(crate) fn prepare_checkpoint(
        self,
        groups: &BTreeMap<u64, Arc<GroupStart>>,
        used: &mut BTreeSet<u64>,
        layout: &acacia_audio_core::SpeakerLayout,
        rate: u32,
        context: &mut super::super::graph_replay::ReplayContext,
    ) -> Result<Box<VoiceTransition>, AudioError> {
        self.validate(rate)?;
        let state = self
            .checkpoint
            .ok_or_else(|| super::super::replay::invalid("missing transition checkpoint"))?;
        let mut gate = |id| {
            let gate = groups
                .get(&id)
                .ok_or_else(|| super::super::replay::invalid("unknown transition gate"))?;
            used.insert(id);
            Ok::<_, AudioError>(Arc::clone(gate))
        };
        let start = gate(state.start)?;
        let progress = Arc::new(TransitionProgress::replay(
            Arc::clone(&start),
            state.progress.sample,
            self.cancellation,
            self.fade_commit,
            Arc::clone(&context.decision_failure),
            &context.graphs.memory,
        )?);
        progress.restore_checkpoint(state.progress)?;
        let bridge = state.bridge.map(|bridge| gate(bridge.start)).transpose()?;
        self.prepare_group(start, progress, bridge, layout, rate, context)
    }
}
