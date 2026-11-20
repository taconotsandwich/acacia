use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};

#[cfg(feature = "test-support")]
pub mod state;
#[cfg(not(feature = "test-support"))]
mod state;

pub(super) use state::SourceMapState;

pub(super) const CAPACITY: usize = 16_384;
test_access! {

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct SourceFrame {
#[cfg(feature="test-support")]
    pub start: f64,
#[cfg(not(feature="test-support"))]
    pub(crate) start: f64,
#[cfg(feature="test-support")]
    pub end: f64,
#[cfg(not(feature="test-support"))]
    pub(crate) end: f64,
#[cfg(feature="test-support")]
    pub advanced: f64,
#[cfg(not(feature="test-support"))]
    pub(crate) advanced: f64,
#[cfg(feature="test-support")]
    pub loop_start: f64,
#[cfg(not(feature="test-support"))]
    pub(crate) loop_start: f64,
#[cfg(feature="test-support")]
    pub loop_end: f64,
#[cfg(not(feature="test-support"))]
    pub(crate) loop_end: f64,
#[cfg(feature="test-support")]
    pub looping: bool,
#[cfg(not(feature="test-support"))]
    pub(crate) looping: bool,
#[cfg(feature="test-support")]
    pub stream: Option<StreamFrame>,
#[cfg(not(feature="test-support"))]
    pub(crate) stream: Option<StreamFrame>,
}
}

test_access! {

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct StreamFrame {
    pub(crate) route: u8,
    pub(crate) generation: u64,
    pub(crate) consumed: u64,
}
}

impl SourceFrame {
    pub(crate) fn at(self, fraction: f64) -> f64 {
        if fraction >= 1.0 {
            return self.end;
        }
        let frame = self.start + self.advanced * fraction;
        if self.looping && self.loop_end > self.loop_start && frame >= self.loop_end {
            self.loop_start + (frame - self.loop_start) % (self.loop_end - self.loop_start)
        } else {
            frame
        }
    }

    pub(crate) fn silent_end(self) -> Self {
        Self {
            start: self.end,
            advanced: 0.0,
            looping: false,
            stream: self.stream.map(|stream| StreamFrame {
                consumed: stream.consumed.saturating_add(self.advanced as u64),
                ..stream
            }),
            ..self
        }
    }
}
test_access! {

#[derive(Clone, Copy, Debug)]
struct Entry {
    index: u64,
    frame: SourceFrame,
}
}

test_access! {

/// Retains native source positions while FFT and sinc lookahead read ahead of
/// playback. Callers drain processed PCM before pushing more native input.
pub(crate) struct SourceMap {
    frames: DspBuffer<Entry>,
}
}

impl SourceMap {
    pub(crate) fn new(memory: &AudioMemory) -> Result<Self, AudioError> {
        // Maximum analysis window (4096), stretched sinc lookahead (3072),
        // one analysis hop (128), and the resampler's bounded PCM queue at
        // 4x tempo fit below this power-of-two capacity.
        Ok(Self {
            frames: DspBuffer::filled(
                CAPACITY,
                Entry {
                    index: u64::MAX,
                    frame: SourceFrame::default(),
                },
                memory,
            )?,
        })
    }
    test_access! {

        pub(crate) fn reset(&mut self) {
            for entry in &mut self.frames {
                entry.index = u64::MAX;
            }
        }
    }

    test_access! {

        pub(crate) fn push(&mut self, index: u64, frame: SourceFrame) {
            let slot = index as usize % self.frames.len();
            self.frames[slot] = Entry { index, frame };
        }
    }

    pub(crate) fn get(&self, index: u64) -> SourceFrame {
        let entry = self.frames[index as usize % self.frames.len()];
        assert_eq!(entry.index, index, "retained source position");
        entry.frame
    }

    pub(crate) fn position(&self, input_frame: f64) -> f64 {
        let frame = acacia_audio_core::resample::snap_source_frame(input_frame);
        self.get(frame.floor() as u64).at(frame.fract())
    }
}
