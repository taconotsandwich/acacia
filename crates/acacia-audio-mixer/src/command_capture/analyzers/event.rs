use super::*;
use crate::command_capture::stream::event::Header;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedAnalyzerBlock {
    pub samples: usize,
    pub channels: usize,
    pub sample_rate: u32,
    pub dsp_sample: u64,
    pub reset: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedClipWrite {
    pub frames: usize,
    pub accepted: usize,
    pub paused: bool,
    pub limit_reached: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedFileWrite {
    pub frames: usize,
    pub accepted: usize,
    pub paused: bool,
    pub stopped: bool,
    pub finished: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum RecordedAnalyzerEvent {
    Block(RecordedAnalyzerBlock),
    ClipWrite(RecordedClipWrite),
    FileWrite(RecordedFileWrite),
    PcmState {
        closed: bool,
        finished: bool,
    },
    PcmWrite {
        frames: usize,
        accepted: usize,
    },
    Onset {
        dsp_sample: u64,
        strength_bits: u32,
        sample_rate: u32,
        accepted: bool,
    },
}

impl RecordedAnalyzerEvent {
    pub(in crate::command_capture) fn header(self) -> Header {
        match self {
            Self::FileWrite(write) => Header {
                kind: 12,
                values: [
                    write.frames as u64,
                    write.accepted as u64,
                    u64::from(write.paused),
                    u64::from(write.stopped),
                    u64::from(write.finished),
                    0,
                    0,
                    0,
                ],
            },
            Self::ClipWrite(write) => Header {
                kind: 11,
                values: [
                    write.frames as u64,
                    write.accepted as u64,
                    u64::from(write.paused),
                    u64::from(write.limit_reached),
                    0,
                    0,
                    0,
                    0,
                ],
            },
            Self::PcmState { closed, finished } => Header {
                kind: 9,
                values: [u64::from(closed), u64::from(finished), 0, 0, 0, 0, 0, 0],
            },
            Self::PcmWrite { frames, accepted } => Header {
                kind: 10,
                values: [frames as u64, accepted as u64, 0, 0, 0, 0, 0, 0],
            },
            Self::Block(block) => Header {
                kind: 7,
                values: [
                    block.samples as u64,
                    block.channels as u64,
                    u64::from(block.sample_rate),
                    block.dsp_sample,
                    u64::from(block.reset),
                    0,
                    0,
                    0,
                ],
            },
            Self::Onset {
                dsp_sample,
                strength_bits,
                sample_rate,
                accepted,
            } => Header {
                kind: 8,
                values: [
                    dsp_sample,
                    u64::from(strength_bits),
                    u64::from(sample_rate),
                    u64::from(accepted),
                    0,
                    0,
                    0,
                    0,
                ],
            },
        }
    }

    pub(in crate::command_capture) fn from_header(header: Header) -> Self {
        let values = header.values;
        match header.kind {
            12 => Self::FileWrite(RecordedFileWrite {
                frames: values[0] as usize,
                accepted: values[1] as usize,
                paused: values[2] != 0,
                stopped: values[3] != 0,
                finished: values[4] != 0,
            }),
            11 => Self::ClipWrite(RecordedClipWrite {
                frames: values[0] as usize,
                accepted: values[1] as usize,
                paused: values[2] != 0,
                limit_reached: values[3] != 0,
            }),
            9 => Self::PcmState {
                closed: values[0] != 0,
                finished: values[1] != 0,
            },
            10 => Self::PcmWrite {
                frames: values[0] as usize,
                accepted: values[1] as usize,
            },
            7 => Self::Block(RecordedAnalyzerBlock {
                samples: values[0] as usize,
                channels: values[1] as usize,
                sample_rate: values[2] as u32,
                dsp_sample: values[3],
                reset: values[4] != 0,
            }),
            8 => Self::Onset {
                dsp_sample: values[0],
                strength_bits: values[1] as u32,
                sample_rate: values[2] as u32,
                accepted: values[3] != 0,
            },
            _ => unreachable!("only native analyzer observations enter the capture buffer"),
        }
    }
    test_access! {

        pub(super) fn validate(
            self,
            definition: &RecordedAnalyzerDefinition,
        ) -> Result<(), AudioError> {
            let valid = match self {
                Self::FileWrite(write) => {
                    definition.allows_file_capture()
                        && write.frames <= 8192
                        && write.accepted <= write.frames
                        && (!(write.paused || write.stopped || write.finished) || write.accepted == 0)
                }
                Self::ClipWrite(write) => {
                    matches!(definition, RecordedAnalyzerDefinition::Recording { .. })
                        && write.frames <= 8192
                        && write.accepted <= write.frames
                        && (!write.paused || (write.accepted == 0 && !write.limit_reached))
                }
                Self::PcmState { .. } => matches!(
                    definition,
                    RecordedAnalyzerDefinition::Pcm { .. }
                        | RecordedAnalyzerDefinition::Recording { .. }
                ),
                Self::PcmWrite { frames, accepted } => {
                    matches!(definition, RecordedAnalyzerDefinition::Pcm { .. })
                        && frames > 0
                        && frames <= 8192
                        && accepted <= frames
                }
                Self::Block(block) => {
                    block.channels != 0
                        && block.channels <= acacia_audio_core::MAX_AUDIO_CHANNELS
                        && block.sample_rate != 0
                        && block.sample_rate <= 384000
                        && block.samples <= 8192 * block.channels
                        && block.samples.is_multiple_of(block.channels)
                        && (!block.reset || definition.allows_reset())
                }
                Self::Onset {
                    strength_bits,
                    sample_rate,
                    ..
                } => {
                    definition.allows_onsets()
                        && sample_rate != 0
                        && sample_rate <= 384000
                        && f32::from_bits(strength_bits).is_finite()
                        && f32::from_bits(strength_bits) > 0.0
                }
            };
            if valid {
                Ok(())
            } else {
                Err(invalid("invalid recorded analyzer observation"))
            }
        }
    }
}
