use super::editor::bake_lighting;
use super::*;
use crate::editor_services::EditorServices;
use crate::game_view_metrics::game_view_surface_metrics;
use crate::render_coordinator::tick::EditorSurfaceMetrics;
use acacia_editor::{host::EditorHost, protocol};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostResponse, EditorHostValue,
    routes::{
        AssetsRoute, AuthoringRoute, BuildRoute, HostRoute, LauncherRoute,
        viewport_active_tool_value,
    },
};

pub struct LiveOutcome {
    pub line: protocol::SessionLineOutcome,
    pub dock_changed: bool,
}

pub struct RequestOutcome {
    pub response: EditorHostResponse,
    pub dock_changed: bool,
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
        Ok(request) => dispatch_request(host, services, metrics, &request),
        Err(error) => RequestOutcome {
            response: EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Invalid editor host request JSON: {error}"),
            ),
            dock_changed: false,
        },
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
) -> RequestOutcome {
    if let Some(target) = &request.target
        && let Err(error) = crate::agentic::validate_target(services, target)
    {
        return RequestOutcome {
            response: EditorHostResponse::error(EditorHostErrorKind::State, error),
            dock_changed: false,
        };
    }
    if let Some(response) = crate::agentic::dispatch(services, metrics, request) {
        return RequestOutcome {
            response,
            dock_changed: false,
        };
    }
    let mut dock_changed = false;
    let response =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || match resolve_control_route(request) {
                Ok(ControlRoute::Live(arguments)) => {
                    dispatch_live(services, metrics, arguments, &mut dock_changed)
                }
                Ok(ControlRoute::Host(spec)) => {
                    dispatch_host(host, services, metrics, spec, request)
                }
                Ok(ControlRoute::Missing) => EditorHost::missing_route(&request.api),
                Err(error) => {
                    EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, error)
                }
            },
        ))
        .unwrap_or_else(|_| {
            EditorHostResponse::error(EditorHostErrorKind::State, "live editor request panicked")
        });
    RequestOutcome {
        response,
        dock_changed,
    }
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
) -> EditorHostResponse {
    let route = match host.validate_request_spec(spec, request) {
        Ok(route) => route,
        Err(response) => return response,
    };
    let recovering_authoring = matches!(route, HostRoute::Authoring(_))
        && services
            .session()
            .borrow()
            .package_refresh_recovery_pending();
    if recovering_authoring {
        return host.dispatch_spec(&mut services.session().borrow_mut(), spec, request);
    }
    match route {
        #[cfg(all(
            feature = "editor-package-acacia-terrain2d",
            feature = "editor-package-acacia-rendering",
            feature = "editor-package-acacia-ui"
        ))]
        HostRoute::Authoring(
            route @ (AuthoringRoute::Terrain2DShapeToolGetState
            | AuthoringRoute::Terrain2DShapeToolSetSelectedPoint
            | AuthoringRoute::Terrain2DShapeToolSelectionChanged),
        ) => services.terrain_shape_tool_route(route, request),
        #[cfg(all(
            feature = "editor-package-acacia-tilemap3d",
            feature = "editor-package-acacia-rendering",
            feature = "editor-package-acacia-ui"
        ))]
        HostRoute::Authoring(
            route @ (AuthoringRoute::Tilemap3DBrushGetState
            | AuthoringRoute::Tilemap3DBrushSetState
            | AuthoringRoute::Tilemap3DBrushChanged),
        ) => services.tilemap_brush_route(route, request),
        #[cfg(all(
            feature = "editor-package-acacia-tilemap3d",
            feature = "editor-package-acacia-rendering",
            feature = "editor-package-acacia-ui"
        ))]
        HostRoute::Authoring(AuthoringRoute::Tileset3DFromSelectedModel) => {
            let collision = request
                .arguments
                .get("collision")
                .and_then(EditorHostValue::as_str)
                .expect("validated required string");
            match crate::model_assets::from_selected_model(&services.session().borrow(), collision)
            {
                Ok(value) => EditorHostResponse::success(Some(value)),
                Err(error) => EditorHostResponse::error(EditorHostErrorKind::State, error),
            }
        }

        HostRoute::Authoring(AuthoringRoute::AuthoringEditorToolsSetActive) => {
            match request
                .arguments
                .get("tool")
                .and_then(EditorHostValue::as_str)
            {
                Some(tool) => {
                    acacia_editor::host::command_response(services.activate_tool(tool), None)
                }
                None => host.dispatch_spec(&mut services.session().borrow_mut(), spec, request),
            }
        }
        HostRoute::Authoring(AuthoringRoute::ViewportsViewportActiveTool)
            if request.arguments.contains_key("value") =>
        {
            match viewport_active_tool_value(&request.arguments) {
                Ok(Some(tool)) => {
                    acacia_editor::host::command_response(services.activate_tool(tool), None)
                }
                Ok(None) => host.dispatch_spec(&mut services.session().borrow_mut(), spec, request),
                Err(message) => {
                    EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
                }
            }
        }
        HostRoute::Build(BuildRoute::BuildBuildPlayer) => {
            services.build_player_route(host, spec, request)
        }
        HostRoute::Assets(
            AssetsRoute::AssetsEditorAssetsImport | AssetsRoute::AssetsEditorAssetsReimport,
        ) => services.import_asset_route(host, spec, request),
        HostRoute::Authoring(AuthoringRoute::AuthoringNavigationBake) => {
            services.bake_navmesh_route(request)
        }
        HostRoute::Application(route) => dispatch_play_application_route(
            services.play_presentation(),
            play_surface(services, metrics),
            route,
            request,
        )
        .unwrap_or_else(|| host.dispatch_spec(&mut services.session().borrow_mut(), spec, request)),
        HostRoute::Launcher(
            route @ (LauncherRoute::LauncherLauncherOpenProject
            | LauncherRoute::LauncherLauncherCreateProject),
        ) => services.project_windows().dispatch_host_route(
            route,
            &mut services.session().borrow_mut(),
            request,
        ),
        _ => host.dispatch_spec(&mut services.session().borrow_mut(), spec, request),
    }
}

fn dispatch_live(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    arguments: LiveArguments,
    dock_changed: &mut bool,
) -> EditorHostResponse {
    match arguments {
        LiveArguments::BuildPipelineBuild(request) => services.build_pipeline_build(request),
        LiveArguments::ViewportRenderFrame { width, height } => {
            capture(services, metrics, LiveSurface::Viewport, width, height)
        }
        LiveArguments::GameViewRenderFrame { width, height } => {
            capture(services, metrics, LiveSurface::GameView, width, height)
        }
        LiveArguments::GameViewPlay(action) => game_view_play(
            services.play_presentation(),
            play_surface(services, metrics),
            action,
        ),
        LiveArguments::GameViewSendText(text) => {
            game_view_send_text(&mut services.session().borrow_mut(), &text)
        }
        LiveArguments::GameViewSendInput(keys) => {
            game_view_send_input(&mut services.session().borrow_mut(), &keys)
        }
        LiveArguments::GameViewInputState => game_view_input_state(&services.session().borrow()),
        LiveArguments::DockSelectPanel(panel) => {
            let response = select_dock_panel(&mut services.dock().borrow_mut(), &panel);
            *dock_changed = response.is_success();
            response
        }
        LiveArguments::LightingBake(action) => bake_lighting(services, action),
        LiveArguments::CancelJob(id) => {
            let hints = services.background().cancel_job(
                &mut services.session().borrow_mut(),
                acacia_editor::session::EditorJobId::from_u64(id),
            );
            let mut response = acacia_editor_protocol::EditorHostResponse::success(None);
            response.refresh_hints = hints.into_iter().map(|hint| format!("{hint:?}")).collect();
            response
        }
        LiveArguments::BuildScripts => {
            build_scripts(&mut services.session().borrow_mut(), services.background())
        }
        LiveArguments::ReloadScripts => reload_scripts(&mut services.session().borrow_mut()),
        LiveArguments::SelectAsset(path) => {
            select_asset(&mut services.session().borrow_mut(), &path)
        }
        LiveArguments::TimelineScrub(action) => scrub_timeline(
            &mut services.session().borrow_mut(),
            services.render(),
            action,
        ),
    }
}

fn capture(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    surface: LiveSurface,
    width: Option<u32>,
    height: Option<u32>,
) -> EditorHostResponse {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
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
