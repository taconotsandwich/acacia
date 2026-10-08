use super::{DspEffectKind, DspSnapshotError};

pub(crate) struct Reader<'a> {
    remaining: &'a [u8],
}

pub(crate) struct FiniteSamples<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn new(kind: DspEffectKind, input: &'a [u8]) -> Result<Self, DspSnapshotError> {
        let mut reader = Self { remaining: input };
        if reader.read::<u8>()? != kind as u8 {
            return Err(DspSnapshotError::InvalidState);
        }
        Ok(reader)
    }

    pub(crate) fn read<T: serde::Deserialize<'a>>(&mut self) -> Result<T, DspSnapshotError> {
        let (value, remaining) = postcard::take_from_bytes(self.remaining)
            .map_err(|_| DspSnapshotError::InvalidState)?;
        self.remaining = remaining;
        Ok(value)
    }

    pub(crate) fn samples(
        &mut self,
        expected: usize,
    ) -> Result<FiniteSamples<'a>, DspSnapshotError> {
        if self.read::<usize>()? != expected {
            return Err(DspSnapshotError::InvalidState);
        }
        let start = self.remaining;
        for _ in 0..expected {
            if !self.read::<f32>()?.is_finite() {
                return Err(DspSnapshotError::InvalidState);
            }
        }
        Ok(FiniteSamples(&start[..start.len() - self.remaining.len()]))
    }

    pub(crate) fn finish(self) -> Result<(), DspSnapshotError> {
        if self.remaining.is_empty() {
            Ok(())
        } else {
            Err(DspSnapshotError::InvalidState)
        }
    }
}

impl FiniteSamples<'_> {
    pub(crate) fn copy_to(self, destination: &mut [f32]) {
        let mut remaining = self.0;
        for sample in destination {
            let (value, rest) = postcard::take_from_bytes::<f32>(remaining)
                .expect("sample bytes were validated before restoring history");
            *sample = value;
            remaining = rest;
        }
        assert!(
            remaining.is_empty(),
            "validated sample count matches destination"
        );
    }
}
