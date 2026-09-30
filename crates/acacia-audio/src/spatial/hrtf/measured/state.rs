use super::*;
use crate::DspSnapshotError;
use serde::{Deserialize, Serialize, Serializer};

#[derive(Serialize, Deserialize)]
struct DatasetState<R = Vec<ResponseState>> {
    sample_rate: u32,
    frames: usize,
    responses: Option<R>,
}

#[derive(Serialize, Deserialize)]
struct ResponseState<P = Vec<[f32; 2]>> {
    direction: Vec3,
    samples: P,
}

#[derive(Serialize, Deserialize)]
struct State<D = DatasetState, P = Vec<[f32; 2]>> {
    dataset: D,
    filter: P,
    target: P,
    history: P,
    cursor: usize,
    direction: Option<Vec3>,
    transition: usize,
}

struct Responses<'a>(&'a HrtfDataset);

impl Serialize for Responses<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.responses.iter().map(|response| ResponseState {
            direction: response.direction,
            samples: response.samples.as_ref(),
        }))
    }
}

impl DatasetState {
    fn matches(&self, dataset: &HrtfDataset) -> bool {
        self.sample_rate == dataset.sample_rate()
            && self.frames == dataset.frames
            && self.responses.as_ref().map_or(dataset.kemar, |responses| {
                responses.len() == dataset.responses.len()
                    && responses
                        .iter()
                        .zip(&dataset.responses)
                        .all(|(saved, current)| {
                            saved.direction == current.direction
                                && saved.samples.as_slice() == current.samples.as_ref()
                        })
            })
    }
}

impl MeasuredHrtf {
    pub(super) fn snapshot_state(&self) -> impl Serialize + '_ {
        State {
            dataset: DatasetState {
                sample_rate: self.dataset.sample_rate(),
                frames: self.dataset.frames,
                responses: (!self.dataset.kemar).then_some(Responses(&self.dataset)),
            },
            filter: self.filter.as_ref(),
            target: self.target.as_ref(),
            history: self.history.as_ref(),
            cursor: self.cursor,
            direction: self.direction,
            transition: self.transition,
        }
    }

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let saved: State = super::super::snapshot::read(super::super::Spatializer::Hrtf, input)?;
        let valid = |values: &[[f32; 2]]| {
            values.len() == self.history.len()
                && values.iter().flatten().all(|value| value.is_finite())
        };
        if !saved.dataset.matches(&self.dataset)
            || !valid(&saved.filter)
            || !valid(&saved.target)
            || !valid(&saved.history)
            || saved.cursor >= self.history.len()
            || saved.transition > (self.dataset.sample_rate() as usize / 1000).max(1)
            || saved.direction.is_some_and(|direction| {
                !direction.is_finite() || (direction.length_squared() - 1.0).abs() > 1e-5
            })
            || (saved.direction.is_none() && saved.transition != 0)
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.filter.copy_from_slice(&saved.filter);
        self.target.copy_from_slice(&saved.target);
        self.history.copy_from_slice(&saved.history);
        self.cursor = saved.cursor;
        self.direction = saved.direction;
        self.transition = saved.transition;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/spatial/measured_state.rs"]
mod tests;
