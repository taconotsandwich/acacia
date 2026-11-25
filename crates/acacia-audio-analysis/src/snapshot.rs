use acacia_audio_effects::DspSnapshotError;
use serde::{Deserialize, Serialize};
#[cfg(feature = "analysis")]
use serde::{Serializer, ser::SerializeSeq};
#[cfg(feature = "analysis")]
use std::io;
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

pub fn size(kind: &str, state: impl Serialize) -> Result<usize, DspSnapshotError> {
    postcard::experimental::serialized_size(&(kind, state))
        .map_err(|_| DspSnapshotError::InvalidState)
}

pub fn write(
    kind: &str,
    state: impl Serialize,
    output: &mut dyn Write,
) -> Result<usize, DspSnapshotError> {
    acacia_audio_effects::dsp::snapshot::write_value((kind, state), output)
}

pub fn read<'a, T: Deserialize<'a>>(kind: &str, input: &'a [u8]) -> Result<T, DspSnapshotError> {
    let ((tag, state), remaining): ((&str, T), _) =
        postcard::take_from_bytes(input).map_err(|_| DspSnapshotError::InvalidState)?;
    if tag != kind || !remaining.is_empty() {
        return Err(DspSnapshotError::InvalidState);
    }
    Ok(state)
}

#[cfg(feature = "analysis")]
pub(crate) struct BorrowedAnalyzerSnapshot<'a> {
    analyzer: &'a dyn crate::AudioAnalyzer,
    size: usize,
}

#[cfg(feature = "analysis")]
impl<'a> BorrowedAnalyzerSnapshot<'a> {
    pub(crate) fn new(analyzer: &'a dyn crate::AudioAnalyzer) -> Result<Self, DspSnapshotError> {
        Ok(Self {
            analyzer,
            size: analyzer.snapshot_size()?,
        })
    }
}

#[cfg(feature = "analysis")]
impl Serialize for BorrowedAnalyzerSnapshot<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut writer = SequenceWriter {
            sequence: serializer.serialize_seq(Some(self.size))?,
            remaining: self.size,
            error: None,
        };
        let result = self.analyzer.write_snapshot(&mut writer);
        if let Some(error) = writer.error {
            return Err(error);
        }
        let written = result.map_err(serde::ser::Error::custom)?;
        if written != self.size || writer.remaining != 0 {
            return Err(serde::ser::Error::custom("analyzer snapshot size changed"));
        }
        writer.sequence.end()
    }
}

#[cfg(feature = "analysis")]
struct SequenceWriter<S: SerializeSeq> {
    sequence: S,
    remaining: usize,
    error: Option<S::Error>,
}

#[cfg(feature = "analysis")]
impl<S: SerializeSeq> Write for SequenceWriter<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.error.is_some() || bytes.len() > self.remaining {
            return Err(io::ErrorKind::WriteZero.into());
        }
        for byte in bytes {
            if let Err(error) = self.sequence.serialize_element(byte) {
                self.error = Some(error);
                return Err(io::ErrorKind::WriteZero.into());
            }
        }
        self.remaining -= bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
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
