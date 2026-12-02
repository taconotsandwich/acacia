//! Live `EditorServices` dispatch for EditorProfiler diagnostics routes.
//!
//! When the active target is `EditorViewport`, routes read and configure the
//! live World View's `RenderCoordinator` directly; `PlayMode`, `Remote`,
//! `Target`, and `EditorConsole` routes delegate cleanly to `EditorHost`.

use acacia_editor::{host::profiler_routes, presentation::EditorProfilerTarget};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue, routes::DiagnosticsRoute,
};

use crate::editor_services::EditorServices;

pub fn dispatch_live(
    services: &EditorServices,
    route: DiagnosticsRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    if route == DiagnosticsRoute::DiagnosticsEditorProfilerTarget {
        let parsed = match profiler_routes::parse_profiler_target_arg(request) {
            Ok(value) => value,
            Err(response) => return Some(response),
        };
        let mut session = services.session().borrow_mut();
        if let Some(target) = parsed {
            session.set_profiler_target(target);
            if target == EditorProfilerTarget::EditorViewport {
                let cfg = services.render().profiler_config();
                session.set_headless_profiler_config(cfg);
            }
        }
        return Some(EditorHostResponse::success(Some(
            profiler_routes::profiler_target_value(session.profiler_target()),
        )));
    }

    let target = services.session().borrow().profiler_target();
    if target != EditorProfilerTarget::EditorViewport {
        return None;
    }

    Some(match route {
        DiagnosticsRoute::DiagnosticsEditorProfilerConfig => config_viewport(services, request),
        DiagnosticsRoute::DiagnosticsEditorProfilerGetSnapshot => snapshot_viewport(services, request),
        DiagnosticsRoute::DiagnosticsEditorProfilerGetFrame => get_frame_viewport(services, request),
        DiagnosticsRoute::DiagnosticsEditorProfilerGetFrames => get_frames_viewport(services, request),
        DiagnosticsRoute::DiagnosticsEditorProfilerClear => {
            services.render().clear_profiler();
            EditorHostResponse::success(None)
        }
        DiagnosticsRoute::DiagnosticsEditorProfilerPause => {
            services.render().set_profiling_enabled(false);
            let cfg = services.render().profiler_config();
            services.session().borrow_mut().set_headless_profiler_config(cfg);
            EditorHostResponse::success(None)
        }
        DiagnosticsRoute::DiagnosticsEditorProfilerResume => {
            services.render().set_profiling_enabled(true);
            let cfg = services.render().profiler_config();
            services.session().borrow_mut().set_headless_profiler_config(cfg);
            EditorHostResponse::success(None)
        }
        DiagnosticsRoute::DiagnosticsEditorProfilerExportChromeTrace => export_viewport(services, request),
        _ => return None,
    })
}

fn config_viewport(services: &EditorServices, request: &EditorHostRequest) -> EditorHostResponse {
    let current = services.render().profiler_config();
    let next = match profiler_routes::parse_config_patch_arg(request, current.clone()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let effective = match next {
        Some(cfg) => {
            services.render().set_profiler_config(cfg.clone());
            services.session().borrow_mut().set_headless_profiler_config(cfg);
            services.render().profiler_config()
        }
        None => current,
    };
    EditorHostResponse::success(Some(profiler_routes::profiler_config_value(&effective)))
}

fn snapshot_viewport(services: &EditorServices, request: &EditorHostRequest) -> EditorHostResponse {
    let frame_id = match profiler_routes::parse_optional_frame_id(request) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let snapshot = services.render().profiler_snapshot(frame_id);
    EditorHostResponse::success(Some(profiler_routes::profiler_snapshot_value(&snapshot)))
}

fn get_frame_viewport(services: &EditorServices, request: &EditorHostRequest) -> EditorHostResponse {
    let frame_id = match profiler_routes::parse_frame_id(request) {
        Ok(id) => id,
        Err(response) => return response,
    };
    match services.render().profiler_frame(frame_id) {
        Some(detail) => EditorHostResponse::success(Some(profiler_routes::frame_detail_value(&detail))),
        None => EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!("Profiler frame {frame_id} is not in the ring buffer."),
        ),
    }
}

fn get_frames_viewport(services: &EditorServices, request: &EditorHostRequest) -> EditorHostResponse {
    let Some((start, end)) = (match profiler_routes::parse_frame_range(request, true) {
        Ok(range) => range,
        Err(response) => return response,
    }) else {
        unreachable!("required frame range returned None");
    };
    let frames = services.render().profiler_frames(start, end);
    EditorHostResponse::success(Some(EditorHostValue::List(
        frames.iter().map(profiler_routes::frame_detail_value).collect(),
    )))
}

fn export_viewport(services: &EditorServices, request: &EditorHostRequest) -> EditorHostResponse {
    let (start, end) = match profiler_routes::parse_frame_range(request, false) {
        Ok(Some(range)) => range,
        Ok(None) => (0, u64::MAX),
        Err(response) => return response,
    };
    let trace = services.render().export_trace_range(start, end);
    EditorHostResponse::success(Some(EditorHostValue::String(trace)))
}
