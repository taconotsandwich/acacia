//! Multi-target profiler coordination across Edit, Play Mode, and Remote runtimes.

use acacia_inspection::profiler_provider::{
    DEFAULT_INSPECTION_MAX_SUMMARIES, PROFILER_INSPECTION_DOMAIN, ProfilerInspectionCommand, ProfilerInspectionQuery,
    ProfilerInspectionReply, decode_reply, encode_command, encode_query,
};
use acacia_inspection::{InspectionRequest, InspectionUnavailable};
use acacia_profiler::{ProfilerConfig, ProfilerDetailLevel, ProfilerFrame, ProfilerSnapshot, ProfilerTarget};

use super::EditorSession;

impl EditorSession {
    /// Synchronizes `ProfilerView.target` with Play Mode enter/exit edges unless
    /// `target_pinned` is set or `Remote` inspection is active.
    pub fn sync_profiler_target_with_play(&mut self) -> bool {
        let active = self.play_session_state().is_active();
        if std::mem::replace(&mut self.profiler_play_active, active) == active {
            return false;
        }
        self.presentation.profiler.auto_switch_play(active)
    }

    pub fn profiler_target(&self) -> ProfilerTarget {
        self.presentation.profiler.target
    }

    pub fn set_profiler_target(&mut self, target: ProfilerTarget) {
        self.presentation.profiler.set_target(target, true);
        self.publish_snapshot();
    }

    pub fn set_profiler_detail_level(&mut self, level: ProfilerDetailLevel) {
        self.presentation.profiler.detail_level = level;
        self.headless_profiler_config.detail_level = level;
        self.publish_snapshot();
    }

    pub fn set_profiler_gpu_enabled(&mut self, enabled: bool) {
        self.presentation.profiler.gpu_profiling = enabled;
        self.headless_profiler_config.gpu_profiling = enabled;
        self.publish_snapshot();
    }

    pub fn headless_profiler_config(&self) -> &ProfilerConfig {
        &self.headless_profiler_config
    }

    pub fn set_headless_profiler_config(&mut self, mut config: ProfilerConfig) {
        config.ring_buffer_capacity = config.ring_buffer_capacity.max(1);
        self.presentation.profiler.detail_level = config.detail_level;
        self.presentation.profiler.gpu_profiling = config.gpu_profiling;
        self.headless_profiler_config = config;
        self.publish_snapshot();
    }

    pub fn inspect_profiler_snapshot(
        &mut self,
        target: ProfilerTarget,
        selected_frame: Option<u64>,
        max_summaries: usize,
    ) -> Result<(ProfilerConfig, ProfilerSnapshot), String> {
        let reply = self.capture_profiler_target(
            target,
            &ProfilerInspectionQuery::Snapshot {
                selected_frame,
                max_summaries,
            },
        )?;
        match reply {
            ProfilerInspectionReply::Snapshot { config, mut snapshot } => {
                snapshot.target = target;
                Ok((config, snapshot))
            }
            other => Err(format!("unexpected profiler inspection reply: {other:?}")),
        }
    }

    pub fn inspect_profiler_config(&mut self, target: ProfilerTarget) -> Result<ProfilerConfig, String> {
        match self.capture_profiler_target(target, &ProfilerInspectionQuery::Config)? {
            ProfilerInspectionReply::Config { config } => Ok(config),
            other => Err(format!("unexpected profiler inspection reply: {other:?}")),
        }
    }

    pub fn inspect_profiler_frame(
        &mut self,
        target: ProfilerTarget,
        frame_id: u64,
    ) -> Result<Option<ProfilerFrame>, String> {
        match self.capture_profiler_target(target, &ProfilerInspectionQuery::GetFrame { frame_id })? {
            ProfilerInspectionReply::Frame { frame } => Ok(frame),
            other => Err(format!("unexpected profiler inspection reply: {other:?}")),
        }
    }

    pub fn inspect_profiler_frames(
        &mut self,
        target: ProfilerTarget,
        start_frame: u64,
        end_frame: u64,
    ) -> Result<Vec<ProfilerFrame>, String> {
        match self.capture_profiler_target(target, &ProfilerInspectionQuery::GetFrames { start_frame, end_frame })? {
            ProfilerInspectionReply::Frames { frames } => Ok(frames),
            other => Err(format!("unexpected profiler inspection reply: {other:?}")),
        }
    }

    pub fn inspect_profiler_chrome_trace(
        &mut self,
        target: ProfilerTarget,
        start_frame: u64,
        end_frame: u64,
    ) -> Result<String, String> {
        match self.capture_profiler_target(
            target,
            &ProfilerInspectionQuery::ExportChromeTrace { start_frame, end_frame },
        )? {
            ProfilerInspectionReply::ChromeTrace { trace } => Ok(trace),
            other => Err(format!("unexpected profiler inspection reply: {other:?}")),
        }
    }

    pub fn command_profiler_config(
        &mut self,
        target: ProfilerTarget,
        config: ProfilerConfig,
    ) -> Result<ProfilerConfig, String> {
        self.presentation.profiler.detail_level = config.detail_level;
        self.presentation.profiler.gpu_profiling = config.gpu_profiling;
        match self.command_profiler_target(target, &ProfilerInspectionCommand::SetConfig { config })? {
            ProfilerInspectionReply::Config { config } => Ok(config),
            other => Err(format!("unexpected profiler inspection reply: {other:?}")),
        }
    }

    pub fn command_profiler_enabled(&mut self, target: ProfilerTarget, enabled: bool) -> Result<(), String> {
        self.command_profiler_target(target, &ProfilerInspectionCommand::SetEnabled { enabled })?;
        Ok(())
    }

    pub fn command_profiler_clear(&mut self, target: ProfilerTarget) -> Result<(), String> {
        self.command_profiler_target(target, &ProfilerInspectionCommand::Clear)?;
        Ok(())
    }

    /// Reads live Play / Remote profiler state using default summary count for the UI tick.
    pub fn tick_inspected_profiler(
        &mut self,
        target: ProfilerTarget,
        selected_frame: Option<u64>,
    ) -> Result<(ProfilerConfig, ProfilerSnapshot), String> {
        self.inspect_profiler_snapshot(target, selected_frame, DEFAULT_INSPECTION_MAX_SUMMARIES)
    }

    fn capture_profiler_target(
        &mut self,
        target: ProfilerTarget,
        query: &ProfilerInspectionQuery,
    ) -> Result<ProfilerInspectionReply, String> {
        let encoded = encode_query(query).map_err(|error| error.to_string())?;
        let snapshot = match target {
            ProfilerTarget::EditorViewport => {
                return Err("EditorViewport profiler runs against the viewport WorldView.".to_owned());
            }
            ProfilerTarget::PlayMode => {
                let session = self
                    .play_inspection_session()
                    .ok_or_else(|| inspection_error(target, InspectionUnavailable::NoSession))?;
                self.inspect_play(InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encoded,
                })
                .map_err(|err| inspection_error(target, err))?
            }
            ProfilerTarget::Remote => {
                let session = self
                    .remote_inspection_session()
                    .ok_or_else(|| inspection_error(target, InspectionUnavailable::NoSession))?;
                self.inspect_remote(InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encoded,
                })
                .map_err(|err| inspection_error(target, err))?
            }
        };
        decode_reply(&snapshot.records).map_err(|error| error.to_string())
    }

    fn command_profiler_target(
        &mut self,
        target: ProfilerTarget,
        command: &ProfilerInspectionCommand,
    ) -> Result<ProfilerInspectionReply, String> {
        let encoded = encode_command(command).map_err(|error| error.to_string())?;
        let snapshot = match target {
            ProfilerTarget::EditorViewport => {
                return Err("EditorViewport profiler runs against the viewport WorldView.".to_owned());
            }
            ProfilerTarget::PlayMode => {
                let session = self
                    .play_inspection_session()
                    .ok_or_else(|| inspection_error(target, InspectionUnavailable::NoSession))?;
                self.command_play(InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encoded,
                })
                .map_err(|err| inspection_error(target, err))?
            }
            ProfilerTarget::Remote => {
                let session = self
                    .remote_inspection_session()
                    .ok_or_else(|| inspection_error(target, InspectionUnavailable::NoSession))?;
                self.command_remote(InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encoded,
                })
                .map_err(|err| inspection_error(target, err))?
            }
        };
        decode_reply(&snapshot.records).map_err(|error| error.to_string())
    }
}

fn inspection_error(target: ProfilerTarget, unavailable: InspectionUnavailable) -> String {
    let label = match target {
        ProfilerTarget::EditorViewport => "EditorViewport",
        ProfilerTarget::PlayMode => "PlayMode",
        ProfilerTarget::Remote => "Remote",
    };
    format!("{label} profiler unavailable: {unavailable}")
}
