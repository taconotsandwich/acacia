//! Runtime inspection provider for engine CPU/GPU profiler snapshots and controls.

use acacia_app::{App, Plugin, ProfilerConfigRes, ProfilerPlugin, ProfilerStateRes};
use acacia_ecs::World;
use acacia_profiler::{
    ProfilerConfig, ProfilerFrame, ProfilerFrameRange, ProfilerSnapshot, ProfilerState,
    trace_export::export_chrome_trace,
};
use serde::{Deserialize, Serialize};

use crate::{
    InspectionProvider, InspectionProviderError, InspectionProviderFactory, InspectionRecord, register_provider,
    summary_record,
};

/// Canonical inspection domain name for engine profiler telemetry.
pub const PROFILER_INSPECTION_DOMAIN: &str = "acacia.profiler";

/// Default maximum timeline bars included in an inspected profiler snapshot.
pub const DEFAULT_INSPECTION_MAX_SUMMARIES: usize = 240;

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
    GetFrames {
        start_frame: u64,
        end_frame: u64,
    },
    ExportChromeTrace {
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
    ChromeTrace {
        trace: String,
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
                .map_err(|error| InspectionProviderError::InvalidQuery(format!("profiler query: {error}")))?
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
            ProfilerInspectionQuery::ExportChromeTrace { start_frame, end_frame } => {
                ProfilerInspectionReply::ChromeTrace {
                    trace: export_trace_range(&state.0, start_frame, end_frame),
                }
            }
        };
        reply_records(&reply)
    }

    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let command = serde_json::from_slice::<ProfilerInspectionCommand>(command)
            .map_err(|error| InspectionProviderError::InvalidCommand(format!("profiler command: {error}")))?;
        match command {
            ProfilerInspectionCommand::SetConfig { config: next_config } => {
                let config = world.get_resource_mut::<ProfilerConfigRes>().ok_or_else(|| {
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
                let config = world.get_resource_mut::<ProfilerConfigRes>().ok_or_else(|| {
                    InspectionProviderError::MissingState("profiler config is not registered on this world".to_owned())
                })?;
                config.0.enabled = enabled;
            }
            ProfilerInspectionCommand::Clear => {
                let state = world.get_resource_mut::<ProfilerStateRes>().ok_or_else(|| {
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
    if start_frame > end_frame {
        return Vec::new();
    }
    state
        .frames_in_range(ProfilerFrameRange { start_frame, end_frame })
        .into_iter()
        .cloned()
        .collect()
}

fn export_trace_range(state: &ProfilerState, start_frame: u64, end_frame: u64) -> String {
    let range = (start_frame != 0 || end_frame != u64::MAX).then_some(ProfilerFrameRange { start_frame, end_frame });
    export_chrome_trace(state, range)
}

fn resize_state_capacity(world: &mut World, capacity: usize) {
    let Some(state) = world.get_resource_mut::<ProfilerStateRes>() else {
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
    let payload = serde_json::to_vec(reply)
        .map_err(|error| InspectionProviderError::Failed(format!("encode profiler reply: {error}")))?;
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
