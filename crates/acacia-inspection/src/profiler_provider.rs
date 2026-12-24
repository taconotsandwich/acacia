//! Runtime inspection provider for engine CPU/GPU profiler snapshots and controls.

use acacia_app::{App, Plugin, ProfilerConfigRes, ProfilerPlugin, ProfilerStateRes};
use acacia_ecs::World;
use acacia_profiler::{ProfilerConfig, ProfilerFrame, ProfilerFrameRange, ProfilerSnapshot, ProfilerState};
use serde::{Deserialize, Serialize};

use crate::{
    InspectionProvider, InspectionProviderError, InspectionProviderFactory, InspectionRecord, register_provider,
    summary_record,
};

/// Canonical inspection domain name for engine profiler telemetry.
pub const PROFILER_INSPECTION_DOMAIN: &str = "acacia.profiler";

/// Default maximum timeline bars included in an inspected profiler snapshot.
pub const DEFAULT_INSPECTION_MAX_SUMMARIES: usize = 240;

/// How many records one answer holds when it has more than one frame. A game
/// keeps hundreds of frames with hundreds of records each, which together are
/// longer than the longest answer that Play or a remote connection carries.
const MAX_FRAME_RECORDS: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ProfilerInspectionQuery {
    Snapshot {
        #[serde(default)]
        selected_frame: Option<u64>,
        #[serde(default = "default_max_summaries")]
        max_summaries: usize,
    },
    Config,
    GetFrame {
        frame_id: u64,
    },
    /// The oldest frames of an inclusive range, as many as one answer holds.
    /// The frames after the last of them are for the next query.
    GetFrames {
        start_frame: u64,
        end_frame: u64,
    },
}

fn default_max_summaries() -> usize {
    DEFAULT_INSPECTION_MAX_SUMMARIES
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ProfilerInspectionCommand {
    SetConfig { config: ProfilerConfig },
    SetEnabled { enabled: bool },
    Clear,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProfilerInspectionReply {
    Snapshot {
        config: ProfilerConfig,
        snapshot: ProfilerSnapshot,
    },
    Config {
        config: ProfilerConfig,
    },
    Frame {
        frame: Option<ProfilerFrame>,
    },
    Frames {
        frames: Vec<ProfilerFrame>,
    },
}

/// Error returned when encoding or decoding profiler inspection messages.
#[derive(Debug, thiserror::Error)]
pub enum ProfilerInspectionCodecError {
    #[error("encode profiler query: {0}")]
    EncodeQuery(#[source] serde_json::Error),
    #[error("encode profiler command: {0}")]
    EncodeCommand(#[source] serde_json::Error),
    #[error("profiler inspection reply contained no records")]
    EmptyReply,
    #[error("decode profiler reply: {0}")]
    DecodeReply(#[source] serde_json::Error),
}

pub fn encode_query(query: &ProfilerInspectionQuery) -> Result<Vec<u8>, ProfilerInspectionCodecError> {
    serde_json::to_vec(query).map_err(ProfilerInspectionCodecError::EncodeQuery)
}

pub fn encode_command(command: &ProfilerInspectionCommand) -> Result<Vec<u8>, ProfilerInspectionCodecError> {
    serde_json::to_vec(command).map_err(ProfilerInspectionCodecError::EncodeCommand)
}

pub fn decode_reply(records: &[InspectionRecord]) -> Result<ProfilerInspectionReply, ProfilerInspectionCodecError> {
    let record = records.first().ok_or(ProfilerInspectionCodecError::EmptyReply)?;
    serde_json::from_slice(&record.payload).map_err(ProfilerInspectionCodecError::DecodeReply)
}

/// Inspection provider exposing `"acacia.profiler"` over the shared inspection transport.
pub struct ProfilerInspectionProvider;

impl InspectionProvider for ProfilerInspectionProvider {
    fn domain(&self) -> &str {
        PROFILER_INSPECTION_DOMAIN
    }

    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let query = if query.is_empty() {
            ProfilerInspectionQuery::Snapshot {
                selected_frame: None,
                max_summaries: DEFAULT_INSPECTION_MAX_SUMMARIES,
            }
        } else {
            serde_json::from_slice::<ProfilerInspectionQuery>(query)
                .map_err(|error| InspectionProviderError::InvalidQuery(Box::new(error)))?
        };
        let config = world
            .get_resource::<ProfilerConfigRes>()
            .map(|res| res.0.clone())
            .unwrap_or_default();
        let state = world.get_resource::<ProfilerStateRes>().ok_or_else(|| {
            InspectionProviderError::MissingState("profiler state is not registered on this world".to_owned())
        })?;
        let reply = match query {
            ProfilerInspectionQuery::Snapshot {
                selected_frame,
                max_summaries,
            } => ProfilerInspectionReply::Snapshot {
                config,
                snapshot: state.0.snapshot(selected_frame, max_summaries),
            },
            ProfilerInspectionQuery::Config => ProfilerInspectionReply::Config { config },
            ProfilerInspectionQuery::GetFrame { frame_id } => ProfilerInspectionReply::Frame {
                frame: state.0.get(frame_id).cloned(),
            },
            ProfilerInspectionQuery::GetFrames { start_frame, end_frame } => ProfilerInspectionReply::Frames {
                frames: frames_in_range(&state.0, start_frame, end_frame),
            },
        };
        reply_records(&reply)
    }

    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let command = serde_json::from_slice::<ProfilerInspectionCommand>(command)
            .map_err(|error| InspectionProviderError::InvalidCommand(Box::new(error)))?;
        match command {
            ProfilerInspectionCommand::SetConfig { config: next_config } => {
                let mut config = world.get_resource_mut::<ProfilerConfigRes>().ok_or_else(|| {
                    InspectionProviderError::MissingState("profiler config is not registered on this world".to_owned())
                })?;
                let prev_capacity = config.0.ring_buffer_capacity;
                let next_capacity = next_config.ring_buffer_capacity.max(1);
                config.0 = next_config;
                config.0.ring_buffer_capacity = next_capacity;
                if prev_capacity != next_capacity {
                    resize_state_capacity(world, next_capacity);
                }
            }
            ProfilerInspectionCommand::SetEnabled { enabled } => {
                let mut config = world.get_resource_mut::<ProfilerConfigRes>().ok_or_else(|| {
                    InspectionProviderError::MissingState("profiler config is not registered on this world".to_owned())
                })?;
                config.0.enabled = enabled;
            }
            ProfilerInspectionCommand::Clear => {
                let mut state = world.get_resource_mut::<ProfilerStateRes>().ok_or_else(|| {
                    InspectionProviderError::MissingState("profiler state is not registered on this world".to_owned())
                })?;
                state.0.clear();
            }
        }
        let config = world
            .get_resource::<ProfilerConfigRes>()
            .map(|res| res.0.clone())
            .unwrap_or_default();
        reply_records(&ProfilerInspectionReply::Config { config })
    }
}

fn frames_in_range(state: &ProfilerState, start_frame: u64, end_frame: u64) -> Vec<ProfilerFrame> {
    let mut frames: Vec<ProfilerFrame> = Vec::new();
    let mut records = 0;
    for frame in state.frames_in_range(ProfilerFrameRange { start_frame, end_frame }) {
        records += record_count(frame);
        if records > MAX_FRAME_RECORDS && !frames.is_empty() {
            break;
        }
        frames.push(frame.clone());
    }
    frames
}

fn record_count(frame: &ProfilerFrame) -> usize {
    frame.systems.len() + frame.spans.len() + frame.counters.len() + frame.gauges.len() + frame.gpu_passes.len()
}

fn resize_state_capacity(world: &mut World, capacity: usize) {
    let Some(mut state) = world.get_resource_mut::<ProfilerStateRes>() else {
        return;
    };
    let kept: Vec<ProfilerFrame> = state.0.frames().iter().cloned().collect();
    let mut resized = ProfilerState::with_target(capacity, state.0.target());
    for record in kept {
        resized.push(record);
    }
    state.0 = resized;
}

fn reply_records(reply: &ProfilerInspectionReply) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
    let payload = serde_json::to_vec(reply).map_err(|error| InspectionProviderError::Domain(Box::new(error)))?;
    Ok(vec![summary_record(payload)])
}

/// Plugin that makes the profiler inspectable: it installs [`ProfilerPlugin`]
/// when no plugin has, and registers [`ProfilerInspectionProvider`].
pub struct ProfilerInspectionPlugin;

impl Plugin for ProfilerInspectionPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<ProfilerConfigRes>().is_none() {
            app.add_plugin(ProfilerPlugin);
        }
        register_provider(
            &mut app.world,
            InspectionProviderFactory(|| Box::new(ProfilerInspectionProvider)),
        );
    }
}

#[cfg(test)]
#[path = "tests/profiler_provider.rs"]
mod tests;
