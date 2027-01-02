use super::*;
use acacia_audio_effects::AudioProcessorSnapshotError;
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

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let mut reader = super::super::snapshot::reader(super::super::BuiltInSpatializer::Hrtf, input)?;
        if reader.read::<u32>()? != self.dataset.sample_rate() || reader.read::<usize>()? != self.dataset.frames {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        if reader.read::<Option<()>>()?.is_some() {
            if reader.read::<usize>()? != self.dataset.responses.len() {
                return Err(AudioProcessorSnapshotError::InvalidState);
            }
            for response in &self.dataset.responses {
                if reader.read::<Vec3>()? != response.direction {
                    return Err(AudioProcessorSnapshotError::InvalidState);
                }
                reader.sequence(response.samples.len(), |index, pair: [f32; 2]| {
                    pair == response.samples[index]
                })?;
            }
        } else if !self.dataset.kemar {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        let finite = |_, pair: [f32; 2]| pair.iter().all(|sample| sample.is_finite());
        let filter = reader.sequence(self.filter.len(), finite)?;
        let target = reader.sequence(self.target.len(), finite)?;
        let history = reader.sequence(self.history.len(), finite)?;
        let cursor: usize = reader.read()?;
        let direction: Option<Vec3> = reader.read()?;
        let transition: usize = reader.read()?;
        reader.finish()?;
        if cursor >= self.history.len()
            || transition > (self.dataset.sample_rate() as usize / 1000).max(1)
            || direction
                .is_some_and(|direction| !direction.is_finite() || (direction.length_squared() - 1.0).abs() > 1e-5)
            || (direction.is_none() && transition != 0)
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        filter.copy_to(&mut self.filter);
        target.copy_to(&mut self.target);
        history.copy_to(&mut self.history);
        self.cursor = cursor;
        self.direction = direction;
        self.transition = transition;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/spatial/measured_state.rs"]
mod tests;
