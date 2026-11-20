use super::*;
use serde::{Deserialize, Serialize};
test_access! {

#[derive(Serialize, Deserialize)]
pub(in crate::analysis::onset) struct State<R = Vec<f32>> {
    previous: R,
    history: R,
    history_head: usize,
    held: usize,
    silence: f32,
    start: u64,
    previous_flux: f32,
    candidate: Option<Candidate>,
    last_onset: Option<u64>,
    count: u64,
    dropped: u64,
}
}

impl Detector {
    test_access! {
        pub(in crate::analysis::onset) fn snapshot(&self) -> State<&[f32]> {
            State {
                previous: &self.previous,
                history: &self.history,
                history_head: self.history_head,
                held: self.held,
                silence: self.silence,
                start: self.start,
                previous_flux: self.previous_flux,
                candidate: self.candidate,
                last_onset: self.last_onset,
                count: self.count,
                dropped: self.dropped,
            }
        }
    }

    pub(in crate::analysis::onset) fn valid_snapshot(&self, state: &State) -> bool {
        let positive = |value: f32| value.is_finite() && value >= 0.0;
        state.previous.len() == self.previous.len()
            && state.history.len() == self.history.len()
            && state.history_head < self.history.len()
            && state.held <= self.history.len()
            && (state.held == self.history.len() || state.history_head == state.held)
            && state
                .previous
                .iter()
                .chain(&state.history)
                .copied()
                .all(positive)
            && state.silence.is_finite()
            && state.silence > 0.0
            && state.silence <= 1.0
            && positive(state.previous_flux)
            && state.dropped <= state.count
            && state.last_onset.is_none() == (state.count == 0)
            && state.last_onset.is_none_or(|sample| sample >= state.start)
            && state.candidate.is_none_or(|candidate| {
                positive(candidate.flux)
                    && positive(candidate.threshold)
                    && positive(candidate.rms)
                    && candidate.center >= state.start
                    && state
                        .last_onset
                        .is_none_or(|sample| sample <= candidate.center)
            })
    }

    pub(in crate::analysis::onset) fn restore(&mut self, state: State) {
        self.previous.copy_from_slice(&state.previous);
        self.history.copy_from_slice(&state.history);
        self.history_head = state.history_head;
        self.held = state.held;
        self.silence = state.silence;
        self.start = state.start;
        self.previous_flux = state.previous_flux;
        self.candidate = state.candidate;
        self.last_onset = state.last_onset;
        self.count = state.count;
        self.dropped = state.dropped;
        self.recording.used();
    }
}
