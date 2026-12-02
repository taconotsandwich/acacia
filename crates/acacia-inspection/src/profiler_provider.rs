//! Runtime inspection provider for engine CPU/GPU profiler snapshots and controls.

use acacia_app::{App, ProfilerConfigRes, ProfilerPlugin, ProfilerStateRes};
use acacia_ecs::World;
use acacia_profiler::{
    FrameDetail, FrameRecord, ProfilerConfig, ProfilerSnapshot, ProfilerState, trace_export::export_chrome_trace,
};
use serde::{Deserialize, Serialize};

use crate::{InspectionProvider, InspectionProviderFactory, InspectionRecord, summary_record};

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
        frame: Option<FrameDetail>,
    },
    Frames {
        frames: Vec<FrameDetail>,
    },
    ChromeTrace {
        trace: String,
    },
}

pub fn encode_query(query: &ProfilerInspectionQuery) -> Result<Vec<u8>, String> {
    serde_json::to_vec(query).map_err(|error| format!("encode profiler query: {error}"))
}

pub fn encode_command(command: &ProfilerInspectionCommand) -> Result<Vec<u8>, String> {
    serde_json::to_vec(command).map_err(|error| format!("encode profiler command: {error}"))
}

pub fn decode_reply(records: &[InspectionRecord]) -> Result<ProfilerInspectionReply, String> {
    let record = records
        .first()
        .ok_or_else(|| "profiler inspection reply contained no records".to_string())?;
    serde_json::from_slice(&record.payload).map_err(|error| format!("decode profiler reply: {error}"))
}

/// Inspection provider exposing `"acacia.profiler"` over the shared inspection transport.
pub struct ProfilerInspectionProvider;

impl InspectionProvider for ProfilerInspectionProvider {
    fn domain(&self) -> &str {
        PROFILER_INSPECTION_DOMAIN
    }

    fn prepare(&self, app: &mut App) {
        if app.world.get_resource::<ProfilerConfigRes>().is_none() {
            app.add_plugin(ProfilerPlugin);
        }
    }

    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let query = if query.is_empty() {
            ProfilerInspectionQuery::Snapshot {
                selected_frame: None,
                max_summaries: DEFAULT_INSPECTION_MAX_SUMMARIES,
            }
        } else {
            serde_json::from_slice::<ProfilerInspectionQuery>(query)
                .map_err(|error| format!("invalid profiler query: {error}"))?
        };
        let config = world
            .get_resource::<ProfilerConfigRes>()
            .map(|res| res.0.clone())
            .unwrap_or_default();
        let state = world
            .get_resource::<ProfilerStateRes>()
            .ok_or_else(|| "profiler state is not registered on this world".to_string())?;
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
                frame: state
                    .0
                    .get(frame_id)
                    .and_then(|_| state.0.snapshot(Some(frame_id), 1).selected_detail),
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

    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        let command = serde_json::from_slice::<ProfilerInspectionCommand>(command)
            .map_err(|error| format!("invalid profiler command: {error}"))?;
        match command {
            ProfilerInspectionCommand::SetConfig { config: next_config } => {
                let config = world
                    .get_resource_mut::<ProfilerConfigRes>()
                    .ok_or_else(|| "profiler config is not registered on this world".to_string())?;
                let prev_capacity = config.0.ring_buffer_capacity;
                let next_capacity = next_config.ring_buffer_capacity.max(1);
                config.0 = next_config;
                config.0.ring_buffer_capacity = next_capacity;
                if prev_capacity != next_capacity {
                    resize_state_capacity(world, next_capacity);
                }
            }
            ProfilerInspectionCommand::SetEnabled { enabled } => {
                let config = world
                    .get_resource_mut::<ProfilerConfigRes>()
                    .ok_or_else(|| "profiler config is not registered on this world".to_string())?;
                config.0.enabled = enabled;
            }
            ProfilerInspectionCommand::Clear => {
                let state = world
                    .get_resource_mut::<ProfilerStateRes>()
                    .ok_or_else(|| "profiler state is not registered on this world".to_string())?;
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

fn frames_in_range(state: &ProfilerState, start_frame: u64, end_frame: u64) -> Vec<FrameDetail> {
    if start_frame > end_frame {
        return Vec::new();
    }
    state
        .frames()
        .iter()
        .filter(|frame| frame.frame_number >= start_frame && frame.frame_number <= end_frame)
        .filter_map(|frame| state.snapshot(Some(frame.frame_number), 1).selected_detail)
        .collect()
}

fn export_trace_range(state: &ProfilerState, start_frame: u64, end_frame: u64) -> String {
    if start_frame == 0 && end_frame == u64::MAX {
        return export_chrome_trace(state);
    }
    let filtered: Vec<FrameRecord> = state
        .frames()
        .iter()
        .filter(|frame| frame.frame_number >= start_frame && frame.frame_number <= end_frame)
        .cloned()
        .collect();
    let mut temp = ProfilerState::new(filtered.len().max(1));
    for record in filtered {
        temp.push(record);
    }
    export_chrome_trace(&temp)
}

fn resize_state_capacity(world: &mut World, capacity: usize) {
    let Some(state) = world.get_resource_mut::<ProfilerStateRes>() else {
        return;
    };
    let kept: Vec<FrameRecord> = state.0.frames().iter().cloned().collect();
    let mut resized = ProfilerState::new(capacity);
    for record in kept {
        resized.push(record);
    }
    state.0 = resized;
}

fn reply_records(reply: &ProfilerInspectionReply) -> Result<Vec<InspectionRecord>, String> {
    let payload = serde_json::to_vec(reply).map_err(|error| format!("encode profiler reply: {error}"))?;
    Ok(vec![summary_record(payload)])
}

const LINKED_PROVIDER: fn() -> Box<dyn InspectionProvider> = || Box::new(ProfilerInspectionProvider);

#[crate::linkme::distributed_slice(crate::registry::LINKED_INSPECTION_PROVIDERS)]
#[linkme(crate = crate::linkme)]
static LINKED_PROFILER_PROVIDER: InspectionProviderFactory = InspectionProviderFactory(LINKED_PROVIDER);

#[cfg(test)]
mod tests {
    use acacia_app::App;
    use acacia_profiler::{DetailLevel, FrameRecord, PhaseTimings, ProfilerConfig};

    use super::*;
    use crate::{InspectionRegistry, InspectionRequest, PlaySessionId};

    #[test]
    fn linked_registry_discovers_and_drives_profiler_provider() {
        let registry = InspectionRegistry::from_linked();
        assert!(registry.domains().contains(&PROFILER_INSPECTION_DOMAIN));

        let mut app = App::new();
        registry.prepare(&mut app);
        let session = PlaySessionId::fresh();

        app.world.resource_mut::<ProfilerStateRes>().0.push(FrameRecord {
            frame_number: 10,
            total_us: 2_500.0,
            phases: PhaseTimings::default(),
            systems: vec![],
            spans: vec![],
            gpu_passes: vec![],
        });
        app.world.resource_mut::<ProfilerStateRes>().0.push(FrameRecord {
            frame_number: 11,
            total_us: 3_000.0,
            phases: PhaseTimings::default(),
            systems: vec![],
            spans: vec![],
            gpu_passes: vec![],
        });

        let snapshot_reply = registry
            .answer_capture(
                Some(session),
                11,
                InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: Vec::new(),
                },
                &app.world,
            )
            .unwrap();
        let ProfilerInspectionReply::Snapshot { config, snapshot } = decode_reply(&snapshot_reply.records).unwrap()
        else {
            panic!("expected Snapshot reply");
        };
        assert!(!config.enabled);
        assert_eq!(snapshot.summaries.len(), 2);
        assert_eq!(snapshot.selected_detail.unwrap().frame_number, 11);

        let updated = ProfilerConfig {
            enabled: true,
            detail_level: DetailLevel::Detailed,
            gpu_profiling: true,
            ring_buffer_capacity: 128,
        };
        let cmd_reply = registry
            .answer_command(
                Some(session),
                11,
                InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encode_command(&ProfilerInspectionCommand::SetConfig {
                        config: updated.clone(),
                    })
                    .unwrap(),
                },
                &mut app.world,
            )
            .unwrap();
        let ProfilerInspectionReply::Config { config: readback } = decode_reply(&cmd_reply.records).unwrap() else {
            panic!("expected Config reply");
        };
        assert!(readback.enabled);
        assert!(readback.gpu_profiling);
        assert_eq!(readback.detail_level, DetailLevel::Detailed);
        assert_eq!(readback.ring_buffer_capacity, 128);

        let range_reply = registry
            .answer_capture(
                Some(session),
                11,
                InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encode_query(&ProfilerInspectionQuery::GetFrames {
                        start_frame: 10,
                        end_frame: 10,
                    })
                    .unwrap(),
                },
                &app.world,
            )
            .unwrap();
        let ProfilerInspectionReply::Frames { frames } = decode_reply(&range_reply.records).unwrap() else {
            panic!("expected Frames reply");
        };
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].frame_number, 10);

        registry
            .answer_command(
                Some(session),
                11,
                InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encode_command(&ProfilerInspectionCommand::Clear).unwrap(),
                },
                &mut app.world,
            )
            .unwrap();
        assert!(app.world.resource::<ProfilerStateRes>().0.is_empty());
    }
}
