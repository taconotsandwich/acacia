use acacia_audio_core::{AudioError, VoiceId};
use serde::{Deserialize, Serialize};

pub trait StreamTrace: std::fmt::Debug + Send + Sync + std::panic::RefUnwindSafe {
    fn id(&self) -> u64;
    fn replaying(&self) -> bool;
    fn record(&self, event: RecordedStreamEvent<&[f32]>);
    fn next(&self) -> Option<&RecordedStreamEvent>;
    fn fail(&self);
}

pub type StreamTraceHandle = std::sync::Arc<dyn StreamTrace>;

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "command replay",
        reason,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamingVoiceCursor {
    pub generation: u64,
    pub consumed_frames: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordedStreamReadStatus {
    Running,
    Flushed,
    Ended,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum RecordedStreamEvent<P = Vec<u32>> {
    Claim {
        generation: u64,
        consumed: u64,
    },
    Primed {
        value: bool,
    },
    Synchronize {
        changed: Option<bool>,
        generation: u64,
        consumed: u64,
    },
    Rate {
        source_rate: f64,
        frames: usize,
        output_rate: u32,
        dsp_sample: u64,
        maximum: f64,
        result: f64,
    },
    Pull {
        requested: usize,
        received: usize,
        status: RecordedStreamReadStatus,
        changed: bool,
        generation: u64,
        consumed: u64,
        ended: bool,
        pcm_bits: P,
    },
    Cursor {
        generation: u64,
        consumed: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedStreamObservation {
    pub stream: u64,
    pub event: RecordedStreamEvent,
}

#[derive(Clone, Copy)]
pub struct CaptureEventHeader {
    pub kind: u32,
    pub values: [u64; 8],
}

impl<P> RecordedStreamEvent<P> {
    pub fn header(&self) -> CaptureEventHeader {
        let mut values = [0; 8];
        let kind = match self {
            Self::Claim {
                generation,
                consumed,
            } => {
                values[..2].copy_from_slice(&[*generation, *consumed]);
                1
            }
            Self::Primed { value } => {
                values[0] = u64::from(*value);
                2
            }
            Self::Synchronize {
                changed,
                generation,
                consumed,
            } => {
                values[..3].copy_from_slice(&[
                    changed.map_or(0, |value| 1 + u64::from(value)),
                    *generation,
                    *consumed,
                ]);
                3
            }
            Self::Rate {
                source_rate,
                frames,
                output_rate,
                dsp_sample,
                maximum,
                result,
            } => {
                values[..6].copy_from_slice(&[
                    source_rate.to_bits(),
                    *frames as u64,
                    u64::from(*output_rate),
                    *dsp_sample,
                    maximum.to_bits(),
                    result.to_bits(),
                ]);
                4
            }
            Self::Pull {
                requested,
                received,
                status,
                changed,
                generation,
                consumed,
                ended,
                ..
            } => {
                values[..7].copy_from_slice(&[
                    *requested as u64,
                    *received as u64,
                    match status {
                        RecordedStreamReadStatus::Running => 0,
                        RecordedStreamReadStatus::Flushed => 1,
                        RecordedStreamReadStatus::Ended => 2,
                    },
                    u64::from(*changed),
                    *generation,
                    *consumed,
                    u64::from(*ended),
                ]);
                5
            }
            Self::Cursor {
                generation,
                consumed,
            } => {
                values[..2].copy_from_slice(&[*generation, *consumed]);
                6
            }
        };
        CaptureEventHeader { kind, values }
    }
}

impl RecordedStreamEvent {
    pub fn from_header(header: CaptureEventHeader, pcm_bits: Vec<u32>) -> Self {
        let v = header.values;
        match header.kind {
            1 => Self::Claim {
                generation: v[0],
                consumed: v[1],
            },
            2 => Self::Primed { value: v[0] != 0 },
            3 => Self::Synchronize {
                changed: match v[0] {
                    0 => None,
                    1 => Some(false),
                    _ => Some(true),
                },
                generation: v[1],
                consumed: v[2],
            },
            4 => Self::Rate {
                source_rate: f64::from_bits(v[0]),
                frames: v[1] as usize,
                output_rate: v[2] as u32,
                dsp_sample: v[3],
                maximum: f64::from_bits(v[4]),
                result: f64::from_bits(v[5]),
            },
            5 => Self::Pull {
                requested: v[0] as usize,
                received: v[1] as usize,
                status: match v[2] {
                    0 => RecordedStreamReadStatus::Running,
                    1 => RecordedStreamReadStatus::Flushed,
                    _ => RecordedStreamReadStatus::Ended,
                },
                changed: v[3] != 0,
                generation: v[4],
                consumed: v[5],
                ended: v[6] != 0,
                pcm_bits,
            },
            6 => Self::Cursor {
                generation: v[0],
                consumed: v[1],
            },
            _ => unreachable!("only native stream observations enter the capture buffer"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedStream {
    pub id: u64,
    pub sample_rate: u32,
    pub channels: u16,
    pub capacity_frames: usize,
    pub decoded_capacity_frames: usize,
    pub claimed_cursor: Option<StreamingVoiceCursor>,
}

impl RecordedStream {
    pub fn validate(&self) -> Result<(), AudioError> {
        if self.id == 0
            || self.sample_rate == 0
            || self.channels == 0
            || usize::from(self.channels) > acacia_audio_core::MAX_AUDIO_CHANNELS
            || self.capacity_frames == 0
            || self.capacity_frames > 16 * 1024 * 1024 / usize::from(self.channels)
            || self.decoded_capacity_frames == 0
            || self.decoded_capacity_frames > 16 * 1024 * 1024 / usize::from(self.channels)
            || self
                .claimed_cursor
                .is_some_and(|cursor| cursor.generation >= 1 << 62)
        {
            return Err(invalid("invalid recorded stream format"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedStreamReplacement {
    pub voice_id: VoiceId,
    pub stream: RecordedStream,
    pub release: Option<RecordedStream>,
    pub start_frame: u64,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub offset_seconds: f64,
}

impl RecordedStreamReplacement {
    pub fn validate(&self) -> Result<(), AudioError> {
        self.stream.validate()?;
        if let Some(release) = self.release {
            release.validate()?;
        }
        if !self.offset_seconds.is_finite() {
            return Err(invalid("invalid recorded stream offset"));
        }
        Ok(())
    }
}
