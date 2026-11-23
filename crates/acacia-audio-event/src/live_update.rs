use acacia_audio_device::state::command_sink::AudioStateInternal as _;
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc, Weak,
    atomic::{AtomicU64, Ordering},
};

use crate::AudioInspection;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::clock::DspClock;

mod edit;
pub use edit::{AudioLiveCaptureHost, AudioLiveContext, AudioLiveEdit, AudioLiveEditResult};
#[cfg(not(target_arch = "wasm32"))]
mod tcp;
#[cfg(not(target_arch = "wasm32"))]
pub use tcp::{AudioLiveUpdate, AudioLiveUpdateOptions, AudioLiveUpdateStatus};

pub const MAX_AUDIO_LIVE_REQUEST_BYTES: usize = 256 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioLiveRequest {
    pub id: u64,
    pub token: String,
    pub command: AudioLiveCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AudioLiveCommand {
    Inspect,
    Edit { runtime: u64, edit: AudioLiveEdit },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioLiveResponse {
    pub id: u64,
    pub runtime: u64,
    pub outcome: AudioLiveOutcome,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AudioLiveOutcome {
    Snapshot {
        snapshot: Box<AudioInspection>,
    },
    Applied {
        result: AudioLiveEditResult,
    },
    Error {
        code: AudioLiveErrorCode,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AudioLiveErrorCode {
    Unauthorized,
    StaleRuntime,
    InvalidRequest,
    QueueFull,
}

/// Transport-independent request handling, including on web hosts that provide
/// their own message channel. Invoke only on the audio control thread.
pub struct AudioLiveSession {
    token: String,
    clock: Weak<DspClock>,
    generation: u64,
    runtime: u64,
}

impl AudioLiveSession {
    pub fn new(token: String) -> Result<Self, AudioError> {
        if !(32..=256).contains(&token.len()) || !token.is_ascii() {
            return Err(invalid("token must contain 32..=256 ASCII bytes"));
        }
        Ok(Self {
            token,
            clock: Weak::new(),
            generation: 0,
            runtime: 0,
        })
    }

    /// The returned bytes contain one response, without a transport frame header.
    /// Malformed/oversized requests fail before applying any edit.
    pub fn process(
        &mut self,
        bytes: &[u8],
        context: &mut AudioLiveContext<'_>,
    ) -> Result<Vec<u8>, AudioError> {
        if bytes.is_empty() || bytes.len() > MAX_AUDIO_LIVE_REQUEST_BYTES {
            return Err(invalid("live-update request exceeds its byte limit"));
        }
        let request: AudioLiveRequest =
            serde_json::from_slice(bytes).map_err(|_| invalid("malformed live-update request"))?;
        let response = self.handle(request, context);
        encode_response(response)
    }

    pub fn handle(
        &mut self,
        request: AudioLiveRequest,
        context: &mut AudioLiveContext<'_>,
    ) -> AudioLiveResponse {
        if !same_token(self.token.as_bytes(), request.token.as_bytes()) {
            return error(
                request.id,
                0,
                AudioLiveErrorCode::Unauthorized,
                "authentication failed",
            );
        }
        self.bind_runtime(context);
        let outcome = match request.command {
            AudioLiveCommand::Inspect => AudioLiveOutcome::Snapshot {
                snapshot: Box::new(
                    AudioInspection::capture(
                        context.audio,
                        context.mixer,
                        context.events.as_deref(),
                        context.beat.as_deref(),
                    )
                    .with_input(context.input)
                    .with_processors(context.processors),
                ),
            },
            AudioLiveCommand::Edit { runtime, edit } => {
                if runtime != self.runtime {
                    return error(
                        request.id,
                        self.runtime,
                        AudioLiveErrorCode::StaleRuntime,
                        "inspect this runtime before applying edits",
                    );
                }
                match edit.apply(context) {
                    Ok(result) => AudioLiveOutcome::Applied { result },
                    Err(error) => AudioLiveOutcome::Error {
                        code: if matches!(
                            error,
                            AudioError::CommandQueueFull | AudioError::NoVoiceSlot
                        ) {
                            AudioLiveErrorCode::QueueFull
                        } else {
                            AudioLiveErrorCode::InvalidRequest
                        },
                        message: error.to_string(),
                    },
                }
            }
        };
        AudioLiveResponse {
            id: request.id,
            runtime: self.runtime,
            outcome,
        }
    }

    fn bind_runtime(&mut self, context: &AudioLiveContext<'_>) {
        let clock = context.audio.clock_handle();
        let generation = context.audio.schedule_generation();
        if self
            .clock
            .upgrade()
            .is_none_or(|old| !Arc::ptr_eq(&old, &clock))
            || generation != self.generation
        {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            self.runtime = NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                .expect("live-update runtime identity space exhausted");
            self.clock = Arc::downgrade(&clock);
            self.generation = generation;
        }
    }
}

fn same_token(expected: &[u8], supplied: &[u8]) -> bool {
    let mut difference = expected.len() ^ supplied.len();
    for (index, byte) in expected.iter().enumerate() {
        difference |= usize::from(*byte ^ supplied.get(index).copied().unwrap_or_default());
    }
    difference == 0
}

fn error(id: u64, runtime: u64, code: AudioLiveErrorCode, message: &str) -> AudioLiveResponse {
    AudioLiveResponse {
        id,
        runtime,
        outcome: AudioLiveOutcome::Error {
            code,
            message: message.into(),
        },
    }
}

fn encode_response(response: AudioLiveResponse) -> Result<Vec<u8>, AudioError> {
    crate::inspection::encode_json(&response).or_else(|_| {
        crate::inspection::encode_json(&error(
            response.id,
            response.runtime,
            AudioLiveErrorCode::InvalidRequest,
            "response exceeds its byte limit or contains invalid data",
        ))
    })
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "live update",
        reason,
    }
}

#[cfg(test)]
#[path = "tests/live_update.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "tests/live_update_wire.rs"]
pub(crate) mod wire_tests;
