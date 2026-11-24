use acacia_audio_effects::DspSnapshotError;
use serde::{Deserialize, Serialize};
use std::io::Write;

pub(super) mod array {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<T: Serialize, S: Serializer, const N: usize>(
        value: &[T; N],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_slice().serialize(serializer)
    }
    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>, const N: usize>(
        deserializer: D,
    ) -> Result<[T; N], D::Error> {
        Vec::<T>::deserialize(deserializer)?
            .try_into()
            .map_err(|_| serde::de::Error::custom("snapshot array length mismatch"))
    }
}

pub(crate) fn size(kind: &str, state: impl Serialize) -> Result<usize, DspSnapshotError> {
    postcard::experimental::serialized_size(&(kind, state))
        .map_err(|_| DspSnapshotError::InvalidState)
}

pub(crate) fn write(
    kind: &str,
    state: impl Serialize,
    output: &mut dyn Write,
) -> Result<usize, DspSnapshotError> {
    acacia_audio_effects::dsp::snapshot::write_value((kind, state), output)
}

pub(crate) fn read<'a, T: Deserialize<'a>>(
    kind: &str,
    input: &'a [u8],
) -> Result<T, DspSnapshotError> {
    let ((tag, state), remaining): ((&str, T), _) =
        postcard::take_from_bytes(input).map_err(|_| DspSnapshotError::InvalidState)?;
    if tag != kind || !remaining.is_empty() {
        return Err(DspSnapshotError::InvalidState);
    }
    Ok(state)
}
test_access! {

#[cfg(feature = "analysis")]
#[derive(Serialize, Deserialize)]
pub(super) struct WindowState<R = Vec<f32>> {
    pub ring: R,
    pub head: usize,
    pub since_hop: usize,
    pub magnitudes: R,
    pub phases: R,
    pub sequence: u64,
    pub dsp_sample: u64,
}
}

#[cfg(feature = "analysis")]
impl WindowState {
    pub fn valid(&self, frames: usize, bands: usize, hop: usize) -> bool {
        self.ring.len() == frames
            && self.magnitudes.len() == bands
            && self.phases.len() == bands
            && self.head < frames
            && self.since_hop < hop
            && self.sequence & 1 == 0
            && self.ring.iter().all(|value| value.is_finite())
            && self
                .magnitudes
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0)
            && self
                .phases
                .iter()
                .all(|value| value.is_finite() && value.abs() <= std::f32::consts::PI)
    }
}
