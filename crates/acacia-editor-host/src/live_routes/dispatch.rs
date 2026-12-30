use super::editor::bake_lighting;
use super::*;
use crate::game_view_metrics::game_view_surface_metrics;
use crate::render_coordinator::tick::EditorSurfaceMetrics;
use acacia_editor::{
    host::{EditorHost, command_response, package_routes},
    protocol,
    session::{EditorCommandResult, EditorJobId},
};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostResponse, EditorHostValue,
    routes::{AssetsRoute, AuthoringRoute, Route, RouteKind, job_start_value, viewport_active_tool_value},
};

pub struct LiveOutcome {
    pub line: protocol::SessionLineOutcome,
    pub dock_changed: bool,
}

/// Who a request comes from, which decides how a [`RouteKind::Job`] route
/// answers it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteCaller {
    /// Code in the editor's process, which holds the session thread. It gets
    /// the run job to observe and the start's message.
    Code,
    /// A step of a run, which lasts as long as the work and ends with its
    /// result.
    Run,
}

/// What a [`RouteKind::Job`] route left of its work when it answered.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteWork {
    /// It goes on as this session job.
    Running(EditorJobId),
    /// Nothing is left of it. The response holds its result, if it made one.
    Over,
}

pub struct RequestOutcome {
    pub response: EditorHostResponse,
    pub dock_changed: bool,
    /// `None` when the response is all there is to the answer.
    pub work: Option<RouteWork>,
}

impl RequestOutcome {
    /// How a route began its work, which goes on as `job` unless there is none.
    pub(crate) fn began(start: EditorCommandResult, job: Option<EditorJobId>) -> Self {
        Self {
            work: Some(job.map_or(RouteWork::Over, RouteWork::Running)),
            ..command_response(start, None).into()
        }
    }
}

impl From<EditorHostResponse> for RequestOutcome {
    fn from(response: EditorHostResponse) -> Self {
        Self {
            response,
            dock_changed: false,
            work: None,
        }
    }
}

/// Execute on the editor's owning thread. The frontend measures native
/// surfaces and applies returned refresh/dock effects after all borrows end.
pub fn dispatch_line(
    host: &EditorHost,
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    line: &str,
) -> LiveOutcome {
    let outcome = match acacia_editor_protocol::decode_request(line) {
        Ok(request) => dispatch_request(host, services, metrics, &request, RouteCaller::Code),
        Err(error) => EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Invalid editor host request JSON: {error}"),
        )
        .into(),
    };
    LiveOutcome {
        line: protocol::session_line_from_response(outcome.response),
        dock_changed: outcome.dock_changed,
    }
}

pub fn dispatch_request(
    host: &EditorHost,
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    request: &EditorHostRequest,
    caller: RouteCaller,
) -> RequestOutcome {
    if let Some(target) = &request.target
        && let Err(error) = crate::agentic::validate_target(services, target)
    {
        return EditorHostResponse::error(EditorHostErrorKind::State, error).into();
    }
    if let Some(response) = crate::agentic::dispatch(services, metrics, request) {
        return response.into();
    }
    if let Some(refusal) = route_spec(&request.api).and_then(|spec| scope_refusal(services, spec.api, spec.scope)) {
        return EditorHostResponse::error(EditorHostErrorKind::State, refusal).into();
    }
    let mut outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match resolve_control_route(request) {
        Ok(ControlRoute::Live(arguments)) => dispatch_live(services, metrics, arguments, caller),
        Ok(ControlRoute::Host(spec)) => dispatch_host(host, services, metrics, spec, request),
        Ok(ControlRoute::Commands(route)) => services.dispatch_commands_route(route, request).into(),
        Ok(ControlRoute::Managed) => services.dispatch_managed_route(request).into(),
        Ok(ControlRoute::Builtin(route)) => crate::agentic::dispatch_builtin(services, route, request).into(),
        Ok(ControlRoute::Worker(spec)) => services.project_route(spec, request, caller),
        Ok(ControlRoute::Missing) => EditorHost::missing_route(&request.api).into(),
        Err(error) => EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error.to_string()).into(),
    }))
    .unwrap_or_else(|_| EditorHostResponse::error(EditorHostErrorKind::State, "live editor request panicked").into());
    if caller == RouteCaller::Code
        && let Some(work) = outcome.work
        && outcome.response.is_success()
    {
        let run = match work {
            RouteWork::Running(job) => crate::agentic::jobs::run_of_session_job(services, job),
            RouteWork::Over => None,
        };
        outcome.response.value = Some(job_start_value(run, outcome.response.message.clone()));
    }
    outcome
}

fn play_surface(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
) -> Option<crate::game_view_metrics::RenderBufferMetrics> {
    game_view_surface_metrics(
        metrics.game_view,
        metrics.world,
        services.play_presentation().game_view_size(),
    )
}

fn dispatch_host(
    host: &EditorHost,
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    spec: &'static RouteSpec,
    request: &EditorHostRequest,
) -> RequestOutcome {
    let mut outcome = match host.validate_request_spec(spec, request) {
        Ok(route) => answer_host(host, services, metrics, route, spec, request),
        Err(response) => response.into(),
    };
    if spec.kind == RouteKind::Job {
        // The session did the work of any that left no job.
        outcome.work.get_or_insert(RouteWork::Over);
    }
    outcome
}

fn answer_host(
    host: &EditorHost,
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    route: Route,
    spec: &'static RouteSpec,
    request: &EditorHostRequest,
) -> RequestOutcome {
    let recovering = matches!(route, Route::Authoring(_) | Route::Package(_))
        && services.session().borrow().package_refresh_recovery_pending();
    if recovering {
        return host
            .dispatch_spec(&mut services.session().borrow_mut(), spec, request)
            .into();
    }
    let response = match route {
        Route::Assets(AssetsRoute::AssetsEditorAssetsImport) => {
            return services.import_assets_route(host, spec, request);
        }
        Route::Assets(AssetsRoute::AssetsEditorAssetsGetPreview) => live_asset_preview(services, request),
        Route::Assets(AssetsRoute::AssetsEditorAssetsStopAssetEditing) => {
            command_response(services.stop_asset_editing(), None)
        }
        Route::Package(route) => match package_routes::dispatch_live(services, route, request) {
            Some(response) if spec.kind == RouteKind::Job => return package_work(response),
            Some(response) => response,
            None => host.dispatch_spec(&mut services.session().borrow_mut(), spec, request),
        },
        Route::Authoring(AuthoringRoute::AuthoringEditorToolsSetActive) => {
            match request.arguments.get("tool").and_then(EditorHostValue::as_str) {
                Some(tool) => command_response(services.activate_tool(tool), None),
                None => host.dispatch_spec(&mut services.session().borrow_mut(), spec, request),
            }
        }
        Route::Authoring(AuthoringRoute::ViewportsViewportActiveTool) if request.arguments.contains_key("value") => {
            match viewport_active_tool_value(&request.arguments) {
                Ok(Some(tool)) => command_response(services.activate_tool(tool), None),
                Ok(None) => host.dispatch_spec(&mut services.session().borrow_mut(), spec, request),
                Err(error) => EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error.to_string()),
            }
        }
        Route::Diagnostics(route) => super::profiler::dispatch_live(services, route, request)
            .unwrap_or_else(|| host.dispatch_spec(&mut services.session().borrow_mut(), spec, request)),
        Route::Application(route) => {
            return dispatch_play_application_route(
                services.play_presentation(),
                services.background(),
                play_surface(services, metrics),
                route,
                request,
            )
            .unwrap_or_else(|| {
                host.dispatch_spec(&mut services.session().borrow_mut(), spec, request)
                    .into()
            });
        }
        _ => host.dispatch_spec(&mut services.session().borrow_mut(), spec, request),
    };
    response.into()
}

/// A package's live handler answers for a [`RouteKind::Job`] route with the
/// session job it started. No one past the host learns that id.
fn package_work(mut response: EditorHostResponse) -> RequestOutcome {
    let started = response.value.take().and_then(|value| value.as_u64());
    RequestOutcome {
        work: started.map(|job| RouteWork::Running(EditorJobId::from_u64(job))),
        ..response.into()
    }
}

fn dispatch_live(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    arguments: LiveArguments,
    caller: RouteCaller,
) -> RequestOutcome {
    let response = match arguments {
        LiveArguments::BuildPlayer(call) => return services.build_player_route(call, caller),
        LiveArguments::BuildScripts => {
            return build_scripts(&mut services.session().borrow_mut(), services.background());
        }
        LiveArguments::ViewportRenderFrame { width, height } => {
            capture(services, metrics, LiveSurface::Viewport, width, height)
        }
        LiveArguments::GameViewRenderFrame { width, height } => {
            capture(services, metrics, LiveSurface::GameView, width, height)
        }
        LiveArguments::GameViewPlay(action) => {
            return game_view_play(
                services.play_presentation(),
                services.background(),
                play_surface(services, metrics),
                action,
            );
        }
        LiveArguments::GameViewSendText(text) => game_view_send_text(&mut services.session().borrow_mut(), &text),
        LiveArguments::GameViewSendInput(keys) => game_view_send_input(&mut services.session().borrow_mut(), &keys),
        LiveArguments::GameViewInputState => game_view_input_state(&services.session().borrow()),
        LiveArguments::DockSelectPanel(panel) => {
            let response = select_dock_panel(&mut services.dock().borrow_mut(), &panel);
            return RequestOutcome {
                dock_changed: response.is_success(),
                ..response.into()
            };
        }
        LiveArguments::LightingBake(action) => return bake_lighting(services, action),
        LiveArguments::ReloadScripts => reload_scripts(&mut services.session().borrow_mut()),
        LiveArguments::SelectAsset(path) => select_asset(&mut services.session().borrow_mut(), &path),
        LiveArguments::TimelineScrub(action) => {
            scrub_timeline(&mut services.session().borrow_mut(), services.render(), action)
        }
        LiveArguments::SetElementImage { canvas, element, image } => {
            set_element_image_live(services, canvas, element, image)
        }
    };
    response.into()
}

fn live_asset_preview(services: &EditorServices, request: &EditorHostRequest) -> EditorHostResponse {
    let id = match acacia_editor::host::route_args::string_arg(request, "id") {
        Ok(id) => id,
        Err(response) => return response,
    };
    let (asset, needs_offscreen) = {
        let session = services.session().borrow();
        let Some(asset) = session.assets().iter().find(|entry| entry.id == id).cloned() else {
            return EditorHostResponse::error(EditorHostErrorKind::Asset, format!("Asset '{id}' was not found."));
        };
        let project_path = session.project_path();
        if project_path.is_empty()
            && (acacia_editor::authoring_source::is_image_path(&asset.path)
                || acacia_editor::package::thumbnail_decoder(&asset.kind, &asset.path).is_some())
        {
            return EditorHostResponse::error(EditorHostErrorKind::Project, "No project is open.");
        }
        match services.thumbnails().decoded_preview_for(&asset, project_path) {
            Ok(Some(preview)) => {
                return EditorHostResponse::success(Some(acacia_editor::thumbnails::asset_preview_value(
                    &id,
                    preview.source_size.0,
                    preview.source_size.1,
                    Some(preview.image.as_ref()),
                )));
            }
            Err(message) => return EditorHostResponse::error(EditorHostErrorKind::Asset, message),
            Ok(None) => {}
        }
        if let Some(render) = services.thumbnails().render_for(&asset.id, &asset.import_action_sha256) {
            return EditorHostResponse::success(Some(acacia_editor::thumbnails::asset_preview_value(
                &id,
                0,
                0,
                Some(render.as_ref()),
            )));
        }
        let is_model_target = crate::model_assets::imported_model_targets(session.assets())
            .iter()
            .any(|target| target.asset_id == asset.id);
        if !is_model_target {
            return EditorHostResponse::success(Some(acacia_editor::thumbnails::asset_preview_value(&id, 0, 0, None)));
        }
        let needs_offscreen =
            services.agentic_board.headless() && crate::viewport_startup::session_supports_render(&session);
        (asset, needs_offscreen)
    };

    if needs_offscreen && let Err(message) = services.ensure_offscreen_renderers() {
        return EditorHostResponse::error(EditorHostErrorKind::State, message);
    }
    let rendered = services
        .background()
        .render_model_thumbnail_now(&services.session().borrow(), &asset.id);
    match rendered {
        Ok(Some(frame)) => {
            let Some(image) = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    "Model thumbnail capture returned invalid RGBA8 dimensions.",
                );
            };
            let value = acacia_editor::thumbnails::asset_preview_value(&id, 0, 0, Some(&image));
            services
                .thumbnails()
                .insert_render(&frame.asset_id, &frame.import_action_sha256, image);
            EditorHostResponse::success(Some(value))
        }
        Ok(None) => EditorHostResponse::success(Some(acacia_editor::thumbnails::asset_preview_value(&id, 0, 0, None))),
        Err(error) => EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!("Failed to render 3D preview for '{}': {error}", asset.path),
        ),
    }
}

fn set_element_image_live(
    services: &EditorServices,
    canvas: u64,
    element: u64,
    image: Option<acacia_editor_protocol::assets::EditorImageWire>,
) -> EditorHostResponse {
    use base64::Engine as _;

    let image = match image {
        None => crate::presentation::EditorElementImage::Nil,
        Some(wire) => {
            let pixels = match base64::engine::general_purpose::STANDARD.decode(&wire.pixels_base64) {
                Ok(pixels) => pixels,
                Err(error) => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!("Invalid base64 image pixels: {error}"),
                    );
                }
            };
            if let Err(error) = acacia_editor_protocol::assets::validate_editor_image(wire.width, wire.height, &pixels)
            {
                return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error.to_string());
            }
            crate::presentation::EditorElementImage::Rgba8 {
                width: wire.width,
                height: wire.height,
                pixels,
            }
        }
    };
    let op = crate::presentation::EditorDomOp::SetImage { canvas, element, image };
    match services.presentation().record_op(op) {
        Some(Ok(())) => EditorHostResponse::success(None),
        Some(Err(acacia_ui_api::UICommandError::WrongValueKind)) => EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            acacia_ui_api::UICommandError::WrongValueKind.to_string(),
        ),
        Some(Err(error)) => EditorHostResponse::error(EditorHostErrorKind::State, error.to_string()),
        None => EditorHostResponse::error(EditorHostErrorKind::State, "No UI presentation endpoint is available."),
    }
}

fn capture(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    surface: LiveSurface,
    width: Option<u32>,
    height: Option<u32>,
) -> EditorHostResponse {
    if let Err(message) = services.ensure_offscreen_renderers() {
        return EditorHostResponse::error(EditorHostErrorKind::State, message);
    }
    render_frame(
        &mut services.session().borrow_mut(),
        services.render(),
        surface,
        metrics.game_view.map(|m| m.surface),
        metrics.game_view.map_or(1.0, |m| m.scale_factor as f32),
        width,
        height,
    )
}
