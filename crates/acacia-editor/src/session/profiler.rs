//! Multi-target profiler coordination across Edit, Play Mode, and Remote runtimes.

use acacia_inspection::profiler_provider::{
    DEFAULT_INSPECTION_MAX_SUMMARIES, PROFILER_INSPECTION_DOMAIN, ProfilerInspectionCodecError,
    ProfilerInspectionCommand, ProfilerInspectionQuery, ProfilerInspectionReply, decode_reply, encode_command,
    encode_query,
};
use acacia_inspection::{InspectionRequest, InspectionUnavailable};
use acacia_profiler::{
    ProfilerConfig, ProfilerDetailLevel, ProfilerFrame, ProfilerSnapshot, ProfilerTarget,
    trace_export::export_chrome_trace,
};

use super::EditorSession;

/// Failure querying or commanding a runtime profiler target.
#[derive(Debug, thiserror::Error)]
pub enum ProfilerInspectionError {
    #[error("EditorViewport profiler runs against the viewport WorldView.")]
    EditorViewportTargetUnsupported,
    #[error("{} profiler unavailable: {source}", target_label(*.target))]
    Unavailable {
        target: ProfilerTarget,
        #[source]
        source: InspectionUnavailable,
    },
    #[error("{0}")]
    EncodeQuery(#[source] ProfilerInspectionCodecError),
    #[error("{0}")]
    EncodeCommand(#[source] ProfilerInspectionCodecError),
    #[error("{0}")]
    DecodeReply(#[source] ProfilerInspectionCodecError),
    #[error("unexpected profiler inspection reply: {reply:?}")]
    UnexpectedReply { reply: Box<ProfilerInspectionReply> },
}

fn target_label(target: ProfilerTarget) -> &'static str {
    match target {
        ProfilerTarget::EditorViewport => "EditorViewport",
        ProfilerTarget::PlayMode => "PlayMode",
        ProfilerTarget::Remote => "Remote",
    }
}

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

    /// Whether `target` currently has an active inspection session.
    pub fn has_profiler_inspection_session(&self, target: ProfilerTarget) -> bool {
        match target {
            ProfilerTarget::EditorViewport => false,
            ProfilerTarget::PlayMode => self.play_inspection_session().is_some(),
            ProfilerTarget::Remote => self.remote_inspection_session().is_some(),
        }
    }

    /// Opaque identity of the active inspection session for `target`, when one
    /// is connected.
    pub fn profiler_inspection_session_key(&self, target: ProfilerTarget) -> Option<String> {
        let session = match target {
            ProfilerTarget::EditorViewport => None,
            ProfilerTarget::PlayMode => self.play_inspection_session(),
            ProfilerTarget::Remote => self.remote_inspection_session(),
        };
        session.map(|id| id.to_string())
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
    ) -> Result<(ProfilerConfig, ProfilerSnapshot), ProfilerInspectionError> {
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
            other => Err(ProfilerInspectionError::UnexpectedReply { reply: Box::new(other) }),
        }
    }

    pub fn inspect_profiler_config(
        &mut self,
        target: ProfilerTarget,
    ) -> Result<ProfilerConfig, ProfilerInspectionError> {
        match self.capture_profiler_target(target, &ProfilerInspectionQuery::Config)? {
            ProfilerInspectionReply::Config { config } => Ok(config),
            other => Err(ProfilerInspectionError::UnexpectedReply { reply: Box::new(other) }),
        }
    }

    pub fn inspect_profiler_frame(
        &mut self,
        target: ProfilerTarget,
        frame_id: u64,
    ) -> Result<Option<ProfilerFrame>, ProfilerInspectionError> {
        match self.capture_profiler_target(target, &ProfilerInspectionQuery::GetFrame { frame_id })? {
            ProfilerInspectionReply::Frame { frame } => Ok(frame),
            other => Err(ProfilerInspectionError::UnexpectedReply { reply: Box::new(other) }),
        }
    }

    /// The frames of an inclusive range that `target` holds now, oldest first.
    ///
    /// One answer holds a part of them, so `target` is asked for the next part
    /// until it has given all. It may record new frames meanwhile: the newest
    /// one it has now ends the range, or the asking could go on without end.
    pub fn inspect_profiler_frames(
        &mut self,
        target: ProfilerTarget,
        start_frame: u64,
        end_frame: u64,
    ) -> Result<Vec<ProfilerFrame>, ProfilerInspectionError> {
        let mut frames = Vec::new();
        let (_, now) = self.inspect_profiler_snapshot(target, None, 1)?;
        let Some(newest) = now.summaries.last() else {
            return Ok(frames);
        };
        let end_frame = end_frame.min(newest.frame_number);
        let mut start_frame = start_frame;
        loop {
            let query = ProfilerInspectionQuery::GetFrames { start_frame, end_frame };
            let part = match self.capture_profiler_target(target, &query)? {
                ProfilerInspectionReply::Frames { frames } => frames,
                other => return Err(ProfilerInspectionError::UnexpectedReply { reply: Box::new(other) }),
            };
            let last = part.last().map(|frame| frame.frame_number);
            frames.extend(part);
            match last {
                Some(last) if (start_frame..end_frame).contains(&last) => start_frame = last + 1,
                _ => return Ok(frames),
            }
        }
    }

    pub fn inspect_profiler_chrome_trace(
        &mut self,
        target: ProfilerTarget,
        start_frame: u64,
        end_frame: u64,
    ) -> Result<String, ProfilerInspectionError> {
        let frames = self.inspect_profiler_frames(target, start_frame, end_frame)?;
        Ok(export_chrome_trace(&frames))
    }

    pub fn command_profiler_config(
        &mut self,
        target: ProfilerTarget,
        config: ProfilerConfig,
    ) -> Result<ProfilerConfig, ProfilerInspectionError> {
        self.presentation.profiler.detail_level = config.detail_level;
        self.presentation.profiler.gpu_profiling = config.gpu_profiling;
        match self.command_profiler_target(target, &ProfilerInspectionCommand::SetConfig { config })? {
            ProfilerInspectionReply::Config { config } => Ok(config),
            other => Err(ProfilerInspectionError::UnexpectedReply { reply: Box::new(other) }),
        }
    }

    pub fn command_profiler_enabled(
        &mut self,
        target: ProfilerTarget,
        enabled: bool,
    ) -> Result<(), ProfilerInspectionError> {
        self.command_profiler_target(target, &ProfilerInspectionCommand::SetEnabled { enabled })?;
        Ok(())
    }

    pub fn command_profiler_clear(&mut self, target: ProfilerTarget) -> Result<(), ProfilerInspectionError> {
        self.command_profiler_target(target, &ProfilerInspectionCommand::Clear)?;
        Ok(())
    }

    /// Reads live Play / Remote profiler state using default summary count for the UI tick.
    pub fn tick_inspected_profiler(
        &mut self,
        target: ProfilerTarget,
        selected_frame: Option<u64>,
    ) -> Result<(ProfilerConfig, ProfilerSnapshot), ProfilerInspectionError> {
        self.inspect_profiler_snapshot(target, selected_frame, DEFAULT_INSPECTION_MAX_SUMMARIES)
    }

    fn capture_profiler_target(
        &mut self,
        target: ProfilerTarget,
        query: &ProfilerInspectionQuery,
    ) -> Result<ProfilerInspectionReply, ProfilerInspectionError> {
        let encoded = encode_query(query).map_err(ProfilerInspectionError::EncodeQuery)?;
        let snapshot = match target {
            ProfilerTarget::EditorViewport => return Err(ProfilerInspectionError::EditorViewportTargetUnsupported),
            ProfilerTarget::PlayMode => {
                let session = self
                    .play_inspection_session()
                    .ok_or(ProfilerInspectionError::Unavailable {
                        target,
                        source: InspectionUnavailable::NoSession,
                    })?;
                self.inspect_play(InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encoded,
                })
                .map_err(|source| ProfilerInspectionError::Unavailable { target, source })?
            }
            ProfilerTarget::Remote => {
                let session = self
                    .remote_inspection_session()
                    .ok_or(ProfilerInspectionError::Unavailable {
                        target,
                        source: InspectionUnavailable::NoSession,
                    })?;
                self.inspect_remote(InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encoded,
                })
                .map_err(|source| ProfilerInspectionError::Unavailable { target, source })?
            }
        };
        decode_reply(&snapshot.records).map_err(ProfilerInspectionError::DecodeReply)
    }

    fn command_profiler_target(
        &mut self,
        target: ProfilerTarget,
        command: &ProfilerInspectionCommand,
    ) -> Result<ProfilerInspectionReply, ProfilerInspectionError> {
        let encoded = encode_command(command).map_err(ProfilerInspectionError::EncodeCommand)?;
        let snapshot = match target {
            ProfilerTarget::EditorViewport => return Err(ProfilerInspectionError::EditorViewportTargetUnsupported),
            ProfilerTarget::PlayMode => {
                let session = self
                    .play_inspection_session()
                    .ok_or(ProfilerInspectionError::Unavailable {
                        target,
                        source: InspectionUnavailable::NoSession,
                    })?;
                self.command_play(InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encoded,
                })
                .map_err(|source| ProfilerInspectionError::Unavailable { target, source })?
            }
            ProfilerTarget::Remote => {
                let session = self
                    .remote_inspection_session()
                    .ok_or(ProfilerInspectionError::Unavailable {
                        target,
                        source: InspectionUnavailable::NoSession,
                    })?;
                self.command_remote(InspectionRequest {
                    session,
                    domain: PROFILER_INSPECTION_DOMAIN.to_owned(),
                    query: encoded,
                })
                .map_err(|source| ProfilerInspectionError::Unavailable { target, source })?
            }
        };
        decode_reply(&snapshot.records).map_err(ProfilerInspectionError::DecodeReply)
    }
}
