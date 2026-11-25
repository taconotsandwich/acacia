use crate::source_graph::runtime::replacement::GraphReplacementInternal;
use acacia_audio_clock::FadeInternal;

use super::{RecordedFade, RecordedGraph, graph::BorrowedGraph};

use crate::GraphReplacementState;
use crate::source_graph::runtime::replacement::{GraphReplacement, GraphVoice};
use acacia_audio_clock::Fade;
use acacia_audio_core::AudioError;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedGraphReplacementState<G = Box<RecordedGraph>> {
    pub graph: G,
    pub at: u64,
    pub requested_fade: Fade,
    pub fade: RecordedFade,
    pub started: bool,
    pub complete: bool,
}

pub(super) type BorrowedReplacementState<'a> = RecordedGraphReplacementState<BorrowedGraph<'a>>;
test_access! {

pub(super) fn capture(voice: &GraphVoice) -> Option<Option<BorrowedReplacementState<'_>>> {
    let Some(replacement) = voice.recording_replacement() else {
        return Some(None);
    };
    if !replacement.has_valid_history() {
        return None;
    }
    Some(Some(RecordedGraphReplacementState {
        graph: BorrowedGraph::checkpoint(&replacement.renderer)?,
        at: replacement.at,
        requested_fade: replacement.requested_fade,
        fade: RecordedFade::capture(&replacement.fade)?,
        started: replacement.started,
        complete: replacement.complete,
    }))
}
}

impl RecordedGraphReplacementState {
    test_access! {
        pub(super) fn validate(&self, current: &RecordedGraph, rate: u32) -> Result<(), AudioError> {
            self.graph.validate(rate)?;
            self.fade.validate()?;
            if self.graph.id == current.id
                || self.graph.channels()? != current.channels()?
                || self.graph.history.is_none()
                || (self.started && current.history.is_none())
                || !self.requested_fade.seconds.is_finite()
                || self.requested_fade.seconds < 0.0
                || (!self.started && (self.complete || self.fade.elapsed != 0))
                || (self.complete && self.fade.active)
                || (self.started && self.fade.duration != 0 && self.fade.elapsed == 0)
                || self.fade.elapsed > self.fade.duration
            {
                return Err(super::replay::invalid(
                    "invalid recorded graph replacement state",
                ));
            }
            let mut expected = acacia_audio_capture_api::FadeState::new_fade_in(
                self.requested_fade.duration_samples(rate),
                self.requested_fade.shape,
            );
            expected.advance_frames(self.fade.elapsed);
            let expected = RecordedFade::capture(&expected).expect("validated finite fade");
            if self.fade.current.to_bits() != expected.current.to_bits()
                || self.fade.target != expected.target
                || self.fade.start != expected.start
                || self.fade.active != expected.active
                || self.fade.shape != expected.shape
                || self.fade.duration != expected.duration
            {
                return Err(super::replay::invalid(
                    "graph replacement fade disagrees with its cursor",
                ));
            }
            Ok(())
        }
    }

    pub(super) fn prepare(
        self,
        rate: u32,
        graphs: &mut super::graph_replay::GraphReplayRegistry,
        streams: &mut super::stream::StreamReplayRegistry,
    ) -> Result<Box<GraphReplacement>, AudioError> {
        let mut replacement = GraphReplacement::new(
            self.graph.prepare(rate, graphs, streams)?,
            self.at,
            self.requested_fade,
        )?;
        replacement.status.value.store(
            if self.started {
                GraphReplacementState::Active as u8
            } else {
                GraphReplacementState::Pending as u8
            },
            Ordering::Release,
        );
        replacement.fade = self.fade.prepare();
        replacement.started = self.started;
        replacement.complete = self.complete;
        if !replacement.has_valid_history() {
            return Err(super::replay::invalid(
                "graph replacement completion disagrees with its tail",
            ));
        }
        Ok(replacement)
    }
}
