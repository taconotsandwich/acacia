use super::*;
use crate::command_capture::processor_snapshot::BorrowedSampleBits;
test_access! {

#[derive(Serialize, Deserialize)]
pub(in crate::source_graph::runtime) enum SavedSample<A = Vec<u32>> {
    Audio(A),
    Float(u32),
    Integer(i32),
    Boolean(bool),
    Trigger(bool),
}
}

impl<'a> SavedSample<BorrowedSampleBits<'a>> {
    test_access! {
        pub(in crate::source_graph::runtime) fn capture(value: &'a Sample) -> Self {
            match value {
                Sample::Audio(value) => Self::Audio(BorrowedSampleBits(value)),
                Sample::Float(value) => Self::Float(value.to_bits()),
                Sample::Integer(value) => Self::Integer(*value),
                Sample::Boolean(value) => Self::Boolean(*value),
                Sample::Trigger(value) => Self::Trigger(*value),
            }
        }
    }
}

impl SavedSample {
    pub(in crate::source_graph::runtime) fn prepare(
        self,
        expected: &Sample,
    ) -> Result<Sample, DspSnapshotError> {
        Ok(match (self, expected) {
            (Self::Audio(values), Sample::Audio(_))
                if values.len() == acacia_audio_core::MAX_AUDIO_CHANNELS =>
            {
                Sample::Audio(std::array::from_fn(|index| f32::from_bits(values[index])))
            }
            (Self::Float(value), Sample::Float(_)) => Sample::Float(f32::from_bits(value)),
            (Self::Integer(value), Sample::Integer(_)) => Sample::Integer(value),
            (Self::Boolean(value), Sample::Boolean(_)) => Sample::Boolean(value),
            (Self::Trigger(value), Sample::Trigger(_)) => Sample::Trigger(value),
            _ => return Err(DspSnapshotError::InvalidState),
        })
    }
}
test_access! {

pub(super) struct Values<'a>(pub(super) &'a [Sample]);
}

impl Serialize for Values<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for value in self.0 {
            sequence.serialize_element(&SavedSample::capture(value))?;
        }
        sequence.end()
    }
}
