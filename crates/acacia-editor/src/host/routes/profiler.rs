//! Shared wire parsing, response encoding, and session routing for
//! EditorProfiler diagnostics host routes.

use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::DiagnosticsRoute,
};
use acacia_profiler::{
    PhaseTimings, ProfilerConfig, ProfilerDetailLevel, ProfilerFrame, ProfilerFrameSummary, ProfilerSnapshot,
    ProfilerTarget,
};

use crate::{
    host::{object, object_bool_field, queries::session as snapshot_queries, u64_arg},
    session::EditorSession,
};

pub fn dispatch_session(
    session: &mut EditorSession,
    route: DiagnosticsRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        DiagnosticsRoute::DiagnosticsEditorProfilerTarget => target_route(session, request),
        DiagnosticsRoute::DiagnosticsEditorProfilerConfig => config_route(session, request),
        DiagnosticsRoute::DiagnosticsEditorProfilerGetSnapshot => snapshot_route(session, request),
        DiagnosticsRoute::DiagnosticsEditorProfilerGetFrame => get_frame_route(session, request),
        DiagnosticsRoute::DiagnosticsEditorProfilerGetFrames => get_frames_route(session, request),
        DiagnosticsRoute::DiagnosticsEditorProfilerClear => clear_route(session),
        DiagnosticsRoute::DiagnosticsEditorProfilerPause => set_enabled_route(session, false, "Paused profiler."),
        DiagnosticsRoute::DiagnosticsEditorProfilerResume => set_enabled_route(session, true, "Resumed profiler."),
        DiagnosticsRoute::DiagnosticsEditorProfilerExportChromeTrace => export_trace_route(session, request),
        _ => snapshot_queries::console_commands(),
    }
}

pub fn profiler_target_value(target: ProfilerTarget) -> EditorHostValue {
    EditorHostValue::String(
        match target {
            ProfilerTarget::EditorViewport => "EditorViewport",
            ProfilerTarget::PlayMode => "PlayMode",
            ProfilerTarget::Remote => "Remote",
        }
        .to_owned(),
    )
}

pub fn parse_profiler_target_arg(request: &EditorHostRequest) -> Result<Option<ProfilerTarget>, EditorHostResponse> {
    let Some(raw) = request.arguments.get("value") else {
        return Ok(None);
    };
    if matches!(raw, EditorHostValue::Null) {
        return Ok(None);
    }
    let Some(name) = raw.as_str() else {
        return Err(invalid_arg(
            request,
            "argument 'value' must be 'EditorViewport', 'PlayMode', or 'Remote'",
        ));
    };
    let parsed = match name.trim() {
        "EditorViewport" | "editorViewport" | "editor_viewport" | "Viewport" | "viewport" => {
            ProfilerTarget::EditorViewport
        }
        "PlayMode" | "playMode" | "play_mode" | "Play" | "play" => ProfilerTarget::PlayMode,
        "Remote" | "remote" => ProfilerTarget::Remote,
        other => {
            return Err(invalid_arg(
                request,
                &format!("unknown profiler target '{other}'; expected 'EditorViewport', 'PlayMode', or 'Remote'"),
            ));
        }
    };
    Ok(Some(parsed))
}

pub fn detail_level_label(level: ProfilerDetailLevel) -> &'static str {
    match level {
        ProfilerDetailLevel::Minimal => "Minimal",
        ProfilerDetailLevel::Standard => "Standard",
        ProfilerDetailLevel::Detailed => "Detailed",
    }
}

pub fn parse_detail_level(name: &str) -> Option<ProfilerDetailLevel> {
    match name.trim() {
        "Minimal" | "minimal" => Some(ProfilerDetailLevel::Minimal),
        "Standard" | "standard" => Some(ProfilerDetailLevel::Standard),
        "Detailed" | "detailed" => Some(ProfilerDetailLevel::Detailed),
        _ => None,
    }
}

pub fn profiler_config_value(config: &ProfilerConfig) -> EditorHostValue {
    object([
        ("enabled", config.enabled.into()),
        ("detailLevel", detail_level_label(config.detail_level).into()),
        ("gpuProfiling", config.gpu_profiling.into()),
        ("ringBufferCapacity", (config.ring_buffer_capacity as u64).into()),
    ])
}

pub fn parse_config_patch_arg(
    request: &EditorHostRequest,
    base: ProfilerConfig,
) -> Result<Option<ProfilerConfig>, EditorHostResponse> {
    let Some(raw) = request.arguments.get("value") else {
        return Ok(None);
    };
    if matches!(raw, EditorHostValue::Null) {
        return Ok(None);
    }
    let EditorHostValue::Object(fields) = raw else {
        return Err(invalid_arg(request, "argument 'value' must be a ProfilerConfig object"));
    };
    let mut updated = base;
    if let Some(enabled) = object_bool_field(fields, "enabled") {
        updated.enabled = enabled;
    } else if fields.contains_key("enabled") {
        return Err(invalid_arg(request, "config.enabled must be a boolean"));
    }
    if let Some(gpu) = object_bool_field(fields, "gpuProfiling") {
        updated.gpu_profiling = gpu;
    } else if fields.contains_key("gpuProfiling") {
        return Err(invalid_arg(request, "config.gpuProfiling must be a boolean"));
    }
    if let Some(level_val) = fields.get("detailLevel") {
        let Some(level_str) = level_val.as_str() else {
            return Err(invalid_arg(request, "config.detailLevel must be a string"));
        };
        updated.detail_level = parse_detail_level(level_str).ok_or_else(|| {
            invalid_arg(
                request,
                &format!("unknown detailLevel '{level_str}'; expected 'Minimal', 'Standard', or 'Detailed'"),
            )
        })?;
    }
    if let Some(capacity_val) = fields.get("ringBufferCapacity") {
        let Some(capacity) = capacity_val.as_u64().filter(|cap| *cap >= 1) else {
            return Err(invalid_arg(
                request,
                "config.ringBufferCapacity must be a positive integer",
            ));
        };
        updated.ring_buffer_capacity = capacity as usize;
    }
    Ok(Some(updated))
}

pub fn parse_optional_frame_id(request: &EditorHostRequest) -> Result<Option<u64>, EditorHostResponse> {
    let Some(raw) = request.arguments.get("frameId") else {
        return Ok(None);
    };
    if matches!(raw, EditorHostValue::Null) {
        return Ok(None);
    }
    raw.as_u64()
        .map(Some)
        .ok_or_else(|| invalid_arg(request, "argument 'frameId' must be an unsigned integer"))
}

pub fn parse_frame_id(request: &EditorHostRequest) -> Result<u64, EditorHostResponse> {
    u64_arg(request, "frameId")
}

pub fn parse_frame_range(
    request: &EditorHostRequest,
    required: bool,
) -> Result<Option<(u64, u64)>, EditorHostResponse> {
    let Some(raw) = request.arguments.get("range") else {
        return if required {
            Err(invalid_arg(request, "requires object argument 'range'"))
        } else {
            Ok(None)
        };
    };
    if matches!(raw, EditorHostValue::Null) {
        return if required {
            Err(invalid_arg(request, "argument 'range' cannot be null"))
        } else {
            Ok(None)
        };
    }
    let EditorHostValue::Object(fields) = raw else {
        return Err(invalid_arg(request, "argument 'range' must be an object"));
    };
    let start = fields
        .get("startFrame")
        .and_then(EditorHostValue::as_u64)
        .ok_or_else(|| invalid_arg(request, "range.startFrame must be an unsigned integer"))?;
    let end = fields
        .get("endFrame")
        .and_then(EditorHostValue::as_u64)
        .ok_or_else(|| invalid_arg(request, "range.endFrame must be an unsigned integer"))?;
    if start > end {
        return Err(invalid_arg(request, "range.startFrame must be <= range.endFrame"));
    }
    Ok(Some((start, end)))
}

pub fn phase_timings_value(phases: &PhaseTimings) -> EditorHostValue {
    object([
        (
            "earlyUpdateUs",
            EditorHostValue::F64(phases.early_update.as_secs_f64() * 1_000_000.0),
        ),
        (
            "fixedUpdateUs",
            EditorHostValue::F64(phases.fixed_update.as_secs_f64() * 1_000_000.0),
        ),
        (
            "updateUs",
            EditorHostValue::F64(phases.update.as_secs_f64() * 1_000_000.0),
        ),
        (
            "lateUpdateUs",
            EditorHostValue::F64(phases.late_update.as_secs_f64() * 1_000_000.0),
        ),
        (
            "preRenderUs",
            EditorHostValue::F64(phases.pre_render.as_secs_f64() * 1_000_000.0),
        ),
        (
            "renderUs",
            EditorHostValue::F64(phases.render.as_secs_f64() * 1_000_000.0),
        ),
        (
            "postRenderUs",
            EditorHostValue::F64(phases.post_render.as_secs_f64() * 1_000_000.0),
        ),
        ("fixedUpdateIterations", (phases.fixed_update_iterations as u64).into()),
    ])
}

pub fn frame_summary_value(summary: &ProfilerFrameSummary) -> EditorHostValue {
    object([
        ("frameNumber", summary.frame_number.into()),
        ("totalUs", EditorHostValue::F64(summary.total_us)),
    ])
}

pub fn profiler_frame_value(frame: &ProfilerFrame) -> EditorHostValue {
    let systems = frame
        .systems
        .iter()
        .map(|sys| {
            object([
                ("name", sys.name.clone().into()),
                ("phase", sys.phase.clone().into()),
                ("startUs", EditorHostValue::F64(sys.start_us)),
                ("durationUs", EditorHostValue::F64(sys.duration_us)),
                ("threadIndex", (sys.thread_index as u64).into()),
                ("exclusive", sys.exclusive.into()),
            ])
        })
        .collect();
    let spans = frame
        .spans
        .iter()
        .map(|span| {
            object([
                ("name", span.name.clone().into()),
                ("startUs", EditorHostValue::F64(span.start_us)),
                ("durationUs", EditorHostValue::F64(span.duration_us)),
                ("depth", u64::from(span.depth).into()),
                ("threadId", span.thread_id.into()),
            ])
        })
        .collect();
    let counters = frame
        .counters
        .iter()
        .map(|counter| {
            object([
                ("name", counter.name.clone().into()),
                ("value", EditorHostValue::I64(counter.value)),
            ])
        })
        .collect();
    let gauges = frame
        .gauges
        .iter()
        .map(|gauge| {
            object([
                ("name", gauge.name.clone().into()),
                ("value", EditorHostValue::F64(gauge.value)),
            ])
        })
        .collect();
    let gpu_passes = frame
        .gpu_passes
        .iter()
        .map(|pass| {
            object([
                ("name", pass.name.clone().into()),
                ("durationUs", EditorHostValue::F64(pass.duration_us)),
            ])
        })
        .collect();
    object([
        ("frameNumber", frame.frame_number.into()),
        ("totalUs", EditorHostValue::F64(frame.total_us)),
        ("droppedSpans", u64::from(frame.dropped_spans).into()),
        ("phases", phase_timings_value(&frame.phases)),
        ("systems", EditorHostValue::List(systems)),
        ("spans", EditorHostValue::List(spans)),
        ("counters", EditorHostValue::List(counters)),
        ("gauges", EditorHostValue::List(gauges)),
        ("gpuPasses", EditorHostValue::List(gpu_passes)),
    ])
}

pub fn profiler_snapshot_value(snapshot: &ProfilerSnapshot) -> EditorHostValue {
    let summaries = snapshot.summaries.iter().map(frame_summary_value).collect();
    let selected = snapshot
        .selected_frame
        .as_ref()
        .map_or(EditorHostValue::Null, profiler_frame_value);
    object([
        ("target", profiler_target_value(snapshot.target)),
        ("summaries", EditorHostValue::List(summaries)),
        ("selectedFrame", selected),
    ])
}

fn target_route(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let requested = match parse_profiler_target_arg(request) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Some(target) = requested {
        session.set_profiler_target(target);
    }
    EditorHostResponse::success(Some(profiler_target_value(session.profiler_target())))
}

fn config_route(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let target = session.profiler_target();
    let current = match target {
        ProfilerTarget::EditorViewport => session.headless_profiler_config().clone(),
        ProfilerTarget::PlayMode | ProfilerTarget::Remote => match session.inspect_profiler_config(target) {
            Ok(config) => config,
            Err(error) => return state_error(error),
        },
    };
    let next = match parse_config_patch_arg(request, current.clone()) {
        Ok(next) => next,
        Err(response) => return response,
    };
    let effective = match (target, next) {
        (ProfilerTarget::EditorViewport, Some(cfg)) => {
            session.set_headless_profiler_config(cfg.clone());
            cfg
        }
        (ProfilerTarget::EditorViewport, None) => current,
        (_, Some(cfg)) => match session.command_profiler_config(target, cfg) {
            Ok(applied) => applied,
            Err(error) => return state_error(error),
        },
        (_, None) => current,
    };
    EditorHostResponse::success(Some(profiler_config_value(&effective)))
}

fn snapshot_route(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let frame_id = match parse_optional_frame_id(request) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let target = session.profiler_target();
    let snapshot = match target {
        ProfilerTarget::EditorViewport => ProfilerSnapshot {
            target: ProfilerTarget::EditorViewport,
            summaries: Vec::new(),
            selected_frame: None,
        },
        ProfilerTarget::PlayMode | ProfilerTarget::Remote => {
            match session.inspect_profiler_snapshot(target, frame_id, 240) {
                Ok((_, snap)) => snap,
                Err(error) => return state_error(error),
            }
        }
    };
    EditorHostResponse::success(Some(profiler_snapshot_value(&snapshot)))
}

fn get_frame_route(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let frame_id = match parse_frame_id(request) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let target = session.profiler_target();
    match target {
        ProfilerTarget::EditorViewport => not_found(frame_id),
        ProfilerTarget::PlayMode | ProfilerTarget::Remote => match session.inspect_profiler_frame(target, frame_id) {
            Ok(Some(detail)) => EditorHostResponse::success(Some(profiler_frame_value(&detail))),
            Ok(None) => not_found(frame_id),
            Err(error) => state_error(error),
        },
    }
}

fn get_frames_route(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let Some((start, end)) = (match parse_frame_range(request, true) {
        Ok(range) => range,
        Err(response) => return response,
    }) else {
        unreachable!("required frame range returned None");
    };
    let target = session.profiler_target();
    let frames = match target {
        ProfilerTarget::EditorViewport => Vec::new(),
        ProfilerTarget::PlayMode | ProfilerTarget::Remote => {
            match session.inspect_profiler_frames(target, start, end) {
                Ok(list) => list,
                Err(error) => return state_error(error),
            }
        }
    };
    EditorHostResponse::success(Some(EditorHostValue::List(
        frames.iter().map(profiler_frame_value).collect(),
    )))
}

fn clear_route(session: &mut EditorSession) -> EditorHostResponse {
    let target = session.profiler_target();
    match target {
        ProfilerTarget::EditorViewport => EditorHostResponse::success(None),
        ProfilerTarget::PlayMode | ProfilerTarget::Remote => match session.command_profiler_clear(target) {
            Ok(()) => EditorHostResponse::success(None),
            Err(error) => state_error(error),
        },
    }
}

fn set_enabled_route(session: &mut EditorSession, enabled: bool, _msg: &str) -> EditorHostResponse {
    let target = session.profiler_target();
    match target {
        ProfilerTarget::EditorViewport => {
            let mut cfg = session.headless_profiler_config().clone();
            cfg.enabled = enabled;
            session.set_headless_profiler_config(cfg);
            EditorHostResponse::success(None)
        }
        ProfilerTarget::PlayMode | ProfilerTarget::Remote => match session.command_profiler_enabled(target, enabled) {
            Ok(()) => EditorHostResponse::success(None),
            Err(error) => state_error(error),
        },
    }
}

fn export_trace_route(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let (start, end) = match parse_frame_range(request, false) {
        Ok(Some(range)) => range,
        Ok(None) => (0, u64::MAX),
        Err(response) => return response,
    };
    let target = session.profiler_target();
    let trace = match target {
        ProfilerTarget::EditorViewport => "[]".to_owned(),
        ProfilerTarget::PlayMode | ProfilerTarget::Remote => {
            match session.inspect_profiler_chrome_trace(target, start, end) {
                Ok(json) => json,
                Err(error) => return state_error(error),
            }
        }
    };
    EditorHostResponse::success(Some(EditorHostValue::String(trace)))
}

fn state_error(message: impl std::fmt::Display) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::State, message.to_string())
}

fn not_found(frame_id: u64) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        format!("Profiler frame {frame_id} is not in the ring buffer."),
    )
}

fn invalid_arg(request: &EditorHostRequest, message: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::InvalidArguments,
        format!("Route '{}' {message}.", request.api),
    )
}
