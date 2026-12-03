use crate::CaptureEventHeader;
use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedAnalyzerObservation {
    pub analyzer: u64,
    pub event: RecordedAnalyzerEvent,
}

impl RecordedAnalyzerEvent {
    pub fn header(self) -> CaptureEventHeader {
        match self {
            Self::FileWrite(write) => CaptureEventHeader {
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
            Self::ClipWrite(write) => CaptureEventHeader {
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
            Self::PcmState { closed, finished } => CaptureEventHeader {
                kind: 9,
                values: [u64::from(closed), u64::from(finished), 0, 0, 0, 0, 0, 0],
            },
            Self::PcmWrite { frames, accepted } => CaptureEventHeader {
                kind: 10,
                values: [frames as u64, accepted as u64, 0, 0, 0, 0, 0, 0],
            },
            Self::Block(block) => CaptureEventHeader {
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
            } => CaptureEventHeader {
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

    pub fn from_header(header: CaptureEventHeader) -> Self {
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
}

#[cfg(test)]
#[path = "tests/analyzer.rs"]
mod tests;
