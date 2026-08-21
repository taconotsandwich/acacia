use super::super::render_coordinator::{
    consume_frame_request, editor_surface_should_render, request_frames,
    viewport_needs_startup_render,
};
use super::super::viewport_startup::viewport_content_ready;
use crate::viewport_contract::ViewportDebugStats;

fn retained_fields<'a>(source: &'a str, declaration: &str) -> &'a str {
    let start = source
        .find(declaration)
        .unwrap_or_else(|| panic!("missing `{declaration}`"));
    let body = &source[start + declaration.len()..];
    let end = body
        .find("\n}")
        .unwrap_or_else(|| panic!("unterminated `{declaration}`"));
    &body[..end]
}

fn app_rust_sources(root: &std::path::Path, sources: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(root).expect("read app source directory") {
        let path = entry.expect("read app source entry").path();
        if path.is_dir() {
            if path.file_name().and_then(|name| name.to_str()) != Some("tests") {
                app_rust_sources(&path, sources);
            }
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
            sources.push(path);
        }
    }
}

#[test]
fn editor_surface_render_predicate_redraws_visible_live_frames() {
    assert!(
        editor_surface_should_render(false, true, 0, false, true),
        "a freshly stepped live frame must redraw a visible surface"
    );
    assert!(
        !editor_surface_should_render(false, true, 0, false, false),
        "an idle visible surface without requests should not redraw"
    );
    assert!(
        editor_surface_should_render(false, true, 1, false, false),
        "explicit frame requests still redraw"
    );
    assert!(
        editor_surface_should_render(false, true, 0, true, false),
        "resize redraws even without a live frame"
    );
    assert!(
        !editor_surface_should_render(false, false, 1, true, true),
        "hidden non-continuous surfaces stay idle"
    );
    assert!(
        editor_surface_should_render(true, false, 0, false, false),
        "continuous drivers such as profiler capture can render while hidden"
    );
}

#[test]
fn startup_render_predicate_preserves_loading_and_readiness_behavior() {
    let idle = ViewportDebugStats::default();
    assert!(!viewport_needs_startup_render(&idle));
    assert!(viewport_content_ready(&idle));

    let loading = ViewportDebugStats {
        asset_loading: 1,
        ..ViewportDebugStats::default()
    };
    assert!(viewport_needs_startup_render(&loading));
    assert!(!viewport_content_ready(&loading));

    let loading_with_failure = ViewportDebugStats {
        asset_loading: 1,
        asset_failed: 1,
        asset_preload_sprites: 1,
        ..ViewportDebugStats::default()
    };
    assert!(viewport_needs_startup_render(&loading_with_failure));
    assert!(!viewport_content_ready(&loading_with_failure));

    let failed = ViewportDebugStats {
        asset_failed: 1,
        asset_preload_sprites: 1,
        ..ViewportDebugStats::default()
    };
    assert!(!viewport_needs_startup_render(&failed));
    assert!(!viewport_content_ready(&failed));

    let missing = ViewportDebugStats {
        asset_missing: 1,
        asset_preload_tilesets: 1,
        ..ViewportDebugStats::default()
    };
    assert!(!viewport_needs_startup_render(&missing));
    assert!(!viewport_content_ready(&missing));

    let sprite_pending = ViewportDebugStats {
        asset_preload_sprites: 1,
        ..ViewportDebugStats::default()
    };
    assert!(viewport_needs_startup_render(&sprite_pending));
    assert!(!viewport_content_ready(&sprite_pending));

    let sprite_ready = ViewportDebugStats {
        asset_preload_sprites: 1,
        prepared_viewable_atlases: 1,
        ..ViewportDebugStats::default()
    };
    assert!(!viewport_needs_startup_render(&sprite_ready));
    assert!(viewport_content_ready(&sprite_ready));

    let tiles_ready = ViewportDebugStats {
        asset_preload_tilesets: 1,
        prepared_tile_viewable_atlases: 1,
        ..ViewportDebugStats::default()
    };
    assert!(!viewport_needs_startup_render(&tiles_ready));
    assert!(viewport_content_ready(&tiles_ready));
}

#[test]
fn render_and_viewport_modules_keep_one_directional_ownership() {
    let app_root = include_str!("../../app.rs");
    let application = include_str!("../../app/application.rs");
    let action_registry = include_str!("../../app/action_registry.rs");
    let dock_layout = include_str!("../../app/dock_actions/layout.rs");
    let live_editor_control = include_str!("../../app/live_editor_control.rs");
    let coordinator = include_str!("../../app/render_coordinator.rs");
    let render_surfaces = include_str!("../../app/render_coordinator/surfaces.rs");
    let startup = include_str!("../../app/viewport_startup.rs");
    let viewport_context = include_str!("../../app/viewport_context.rs");
    let viewport_surfaces = include_str!("../../app/viewport_surfaces.rs");
    let preview = include_str!("../../app/viewport_preview.rs");
    let preview_input = include_str!("../../app/asset_preview_input.rs");

    assert!(app_root.contains("mod viewport_context;"));
    assert!(app_root
        .contains("#[cfg(feature = \"editor-package-acacia-ui\")]\nmod asset_preview_input;"));
    assert!(application.contains("use super::viewport_context::sync_viewport_context_from_dock;"));
    assert!(
        dock_layout.contains("use crate::app::viewport_context::sync_viewport_context_from_dock;")
    );
    assert!(live_editor_control
        .contains("use super::viewport_context::sync_viewport_context_from_dock;"));
    assert!(action_registry.contains("use super::asset_preview_input::wire_asset_preview_input;"));

    for (name, source) in [
        ("render_coordinator.rs", coordinator),
        ("render_coordinator/surfaces.rs", render_surfaces),
    ] {
        assert!(
            !source.contains("viewport_startup"),
            "{name} must not depend back on renderer startup"
        );
    }
    assert!(
        !viewport_surfaces.contains("RenderCoordinator")
            && !viewport_surfaces.contains("surface_sync"),
        "presentation-only viewport surfaces must not orchestrate rendering or hierarchy sync"
    );
    assert!(
        !preview.contains("ActionContext"),
        "viewport preview construction must not depend on the action aggregate"
    );

    assert!(coordinator.contains("fn viewport_needs_startup_render("));
    assert!(!startup.contains("fn viewport_needs_startup_render("));
    assert!(viewport_context.contains("fn sync_viewport_context_from_dock("));
    assert!(!viewport_surfaces.contains("fn sync_viewport_context_from_dock("));
    assert!(preview_input.contains("fn wire_asset_preview_input("));
    assert!(!preview.contains("fn wire_asset_preview_input("));

    let app_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");
    let mut sources = Vec::new();
    app_rust_sources(&app_dir, &mut sources);
    for (function, expected_owner) in [
        ("viewport_needs_startup_render", "render_coordinator.rs"),
        ("sync_viewport_context_from_dock", "viewport_context.rs"),
        ("wire_asset_preview_input", "asset_preview_input.rs"),
    ] {
        let declaration = format!("fn {function}(");
        let mut owners = sources
            .iter()
            .filter(|path| {
                std::fs::read_to_string(path)
                    .expect("read app Rust source")
                    .contains(&declaration)
            })
            .map(|path| {
                path.strip_prefix(&app_dir)
                    .expect("app source under app root")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect::<Vec<_>>();
        owners.sort();
        assert_eq!(
            owners,
            vec![expected_owner.to_string()],
            "`{function}` must have one direct owner"
        );
    }
}

#[test]
fn ui_resources_explicitly_owns_and_routes_thumbnail_cache() {
    let app_root_source = include_str!("../../app.rs");
    let application = include_str!("../../app/application.rs");
    let action_context = include_str!("../../app/action_context.rs");
    let ui_resources = include_str!("../../app/ui_resources.rs");
    let render_timer = include_str!("../../app/render_timer.rs");
    let render_surfaces = include_str!("../../app/render_coordinator/surfaces.rs");
    let model_thumbnails = include_str!("../../app/background_work/model_thumbnails.rs");
    let surface_sync = include_str!("../../app/surface_sync.rs");

    assert!(
        app_root_source.contains("mod ui_resources;"),
        "app root must register the cohesive UI-resource owner"
    );
    assert!(
        !app_root_source.contains("mod shared_state;"),
        "the retired ambient shared-state module must stay removed"
    );
    assert_eq!(
        ui_resources.matches("thumbnails: ThumbnailCache,").count(),
        1,
        "UiResources must directly own exactly one thumbnail cache"
    );
    assert!(
        ui_resources.contains("pub(super) fn thumbnails(&self) -> &ThumbnailCache")
            && ui_resources.contains("&self.thumbnails"),
        "UiResources must expose the owned cache only by shared reference"
    );
    assert!(
        !ui_resources.contains("#[derive(Clone)]"),
        "the UI-resource aggregate must retain one application-owned identity"
    );
    assert!(action_context.contains("ui: UiResources,"));
    assert!(action_context.contains("pub(super) fn ui(&self) -> &UiResources"));
    assert!(application.contains("let ui = UiResources::new();"));
    assert!(application.contains("actions.ui().thumbnails().clear_all();"));

    assert_eq!(
        render_surfaces
            .matches("pub(in crate::app) thumbnails: &'a ThumbnailCache,")
            .count(),
        1,
        "the asset-preview drive must carry exactly one borrowed thumbnail capability"
    );
    assert!(
        render_timer.contains("asset_preview: AssetPreviewSurfaceDrive {")
            && render_timer.contains("thumbnails: actions.ui().thumbnails(),"),
        "the render timer must route the application-owned cache into the narrow preview input"
    );
    assert!(
        render_surfaces.contains("let AssetPreviewSurfaceDrive {")
            && render_surfaces.contains("thumbnails.image_preview_for("),
        "the asset-preview leaf must consume the thumbnail capability from its input"
    );
    assert!(
        !render_surfaces.contains("UiResources"),
        "the render leaf must consume only the thumbnail capability it needs"
    );

    assert!(model_thumbnails.contains("floating_windows: &FloatingWindows,"));
    assert!(model_thumbnails.contains("thumbnails: &ThumbnailCache,"));
    assert!(model_thumbnails.contains("thumbnails.insert_render("));
    assert!(
        !model_thumbnails.contains("UiResources"),
        "the thumbnail leaf must not depend on the application aggregate"
    );

    for funnel in ["fn sync_all_surfaces(", "fn sync_hints_surfaces("] {
        let start = surface_sync
            .find(funnel)
            .unwrap_or_else(|| panic!("missing `{funnel}`"));
        let body = &surface_sync[start..];
        let end = body
            .find("\n}\n")
            .unwrap_or_else(|| panic!("unterminated `{funnel}`"));
        let body = &body[..end];
        assert!(
            body.contains("floating_windows: &FloatingWindows")
                && body.contains("thumbnails: &ThumbnailCache"),
            "{funnel} must receive narrow resources explicitly"
        );
        assert!(
            body.contains("thumbnails"),
            "{funnel} must pass the explicit thumbnail cache to its sinks"
        );
    }

    let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let app_root = source_root.join("app");
    assert!(
        !app_root.join("shared_state.rs").exists(),
        "the retired shared-state module file must stay deleted"
    );
    let mut sources = vec![source_root.join("app.rs")];
    app_rust_sources(&app_root, &mut sources);
    for path in sources {
        let source = std::fs::read_to_string(&path).expect("read app Rust source");
        for ambient_thumbnail in [
            "thread_local!",
            "static THUMB",
            "THUMBS",
            "clear_thumbnail_cache",
            "shared_state::",
        ] {
            assert!(
                !source.contains(ambient_thumbnail),
                "{} retained ambient thumbnail authority `{ambient_thumbnail}`",
                path.display()
            );
        }
    }
}

#[test]
fn visible_rendering_is_owned_by_one_coordinator() {
    let application = include_str!("../../app/application.rs");
    let action_context = include_str!("../../app/action_context.rs");
    let presentation = include_str!("../../app/play_actions/presentation.rs");
    let live_control = include_str!("../../app/live_control.rs");
    let ui_resources = include_str!("../../app/ui_resources.rs");
    let coordinator = include_str!("../../app/render_coordinator.rs");
    let surfaces = include_str!("../../app/render_coordinator/surfaces.rs");
    let startup = include_str!("../../app/viewport_startup.rs");

    assert_eq!(
        application.matches("RenderCoordinator::new(").count(),
        1,
        "EditorApplication must construct exactly one visible RenderCoordinator"
    );
    assert!(application
        .contains("let (visible_renderers, thumbnail_renderer) = renderers.into_domains();"));
    assert!(application.contains(
        "let render = RenderCoordinator::new(visible_renderers, VIEWPORT_SETTLE_FRAME_REQUESTS);"
    ));
    for leaked_state in [
        "Rc::new(RefCell::new(VIEWPORT_SETTLE_FRAME_REQUESTS))",
        "TimelineScrubState::default()",
        "ReflectHandles",
        "viewport_frame_requests",
        "asset_preview_frame_requests",
        "game_view_frame_requests",
    ] {
        assert!(
            !application.contains(leaked_state),
            "EditorApplication must not retain pre-coordinator render state `{leaked_state}`"
        );
    }

    let presentation_fields =
        retained_fields(presentation, "pub(in crate::app) struct PlayPresentation {");
    let action_fields = retained_fields(action_context, "pub(super) struct ActionState {");
    for (owner, fields) in [
        ("PlayPresentation", presentation_fields),
        ("ActionState", action_fields),
    ] {
        assert!(
            fields.contains("render: RenderCoordinator,"),
            "{owner} must retain the shared RenderCoordinator"
        );
        for leaked_state in [
            "ViewportRenderer",
            "Rc<RefCell<u8>>",
            "TimelineScrubState",
            "ViewportPreviewKey",
            "frame_requests",
            "scrubbing",
            "renderer:",
            "play_renderer:",
        ] {
            assert!(
                !fields.contains(leaked_state),
                "{owner} retained raw visible render state `{leaked_state}`"
            );
        }
    }

    let dispatcher_fields = retained_fields(live_control, "pub(super) struct LiveDispatcher {");
    assert!(dispatcher_fields.contains("host: EditorHost,"));
    assert!(dispatcher_fields.contains("actions: ActionContext,"));
    for duplicated_handle in [
        "session:",
        "project_windows:",
        "play_presentation:",
        "render:",
        "dock:",
        "background:",
    ] {
        assert!(
            !dispatcher_fields.contains(duplicated_handle),
            "LiveDispatcher duplicated ActionContext handle `{duplicated_handle}`"
        );
    }

    assert!(!ui_resources.contains("RenderCoordinator"));
    assert!(!ui_resources.contains("ReflectHandles"));

    for field in [
        "viewport: ViewportRenderer,",
        "asset_preview: ViewportRenderer,",
        "game_view: ViewportRenderer,",
        "viewport_requests: u8,",
        "asset_preview_requests: u8,",
        "game_view_requests: u8,",
        "active_viewport_preview: Option<ViewportPreviewKey>,",
        "active_asset_preview: Option<ViewportPreviewKey>,",
        "timeline_scrub: TimelineScrubState,",
    ] {
        assert!(
            coordinator.contains(field),
            "RenderCoordinator must own `{field}`"
        );
    }

    // StartupRenderers and VisibleRenderers are short-lived, non-cloneable move
    // bundles. The render-domain bundle is consumed immediately by the
    // coordinator and never becomes a second shared owner.
    assert!(startup.contains("pub(super) struct StartupRenderers {"));
    assert!(coordinator.contains("pub(super) struct VisibleRenderers {"));
    assert!(!startup.contains("#[derive(Clone)]\npub(super) struct StartupRenderers"));
    assert!(!coordinator.contains("#[derive(Clone)]\npub(super) struct VisibleRenderers"));
    assert!(startup.contains("use super::render_coordinator::VisibleRenderers;"));
    assert!(!coordinator.contains("viewport_startup::VisibleRenderers"));
    assert!(coordinator.contains("let VisibleRenderers {"));

    for raw_access in [
        "fn with_viewport(",
        "fn with_viewport_mut(",
        "fn with_asset_preview_mut(",
        "fn drive_viewport(",
        "fn drive_asset_preview(",
        "fn drive_game_view(",
    ] {
        assert!(
            !coordinator.contains(raw_access),
            "RenderCoordinator must expose domain operations, not raw access `{raw_access}`"
        );
    }
    assert_eq!(
        surfaces.matches("fn drive_visible_surfaces(").count(),
        1,
        "visible render ticking must cross one aggregate coordinator boundary"
    );

    let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let app_root = source_root.join("app");
    let coordinator_path = app_root.join("render_coordinator.rs");
    let startup_path = app_root.join("viewport_startup.rs");
    let background_path = app_root.join("background_work.rs");
    let mut sources = vec![source_root.join("app.rs")];
    app_rust_sources(&app_root, &mut sources);
    for path in sources {
        if path == coordinator_path || path == startup_path {
            continue;
        }
        let mut source = std::fs::read_to_string(&path).expect("read app Rust source");
        if path == background_path {
            source = source.replace("thumbnail_renderer: ViewportRenderer,", "");
        }
        for ownership_field in [
            "viewport: ViewportRenderer,",
            "asset_preview: ViewportRenderer,",
            "game_view: ViewportRenderer,",
            "renderer: ViewportRenderer,",
            "asset_preview_renderer: ViewportRenderer,",
            "play_renderer: ViewportRenderer,",
            "renderer: Rc<RefCell<ViewportRenderer>>",
            "play_renderer: Rc<RefCell<ViewportRenderer>>",
            "asset_preview_renderer: Rc<RefCell<ViewportRenderer>>",
            "viewport_frame_requests: Rc<RefCell<u8>>",
            "asset_preview_frame_requests: Rc<RefCell<u8>>",
            "game_view_frame_requests: Rc<RefCell<u8>>",
        ] {
            assert!(
                !source.contains(ownership_field),
                "{} retained visible renderer ownership field `{ownership_field}`",
                path.display()
            );
        }
    }
}

#[test]
fn render_request_demand_coalesces_and_consumes_without_loss() {
    let mut pending = 0;
    request_frames(&mut pending, 3);
    assert_eq!(pending, 3);

    request_frames(&mut pending, 1);
    assert_eq!(
        pending, 3,
        "a smaller request must not consume redraw budget"
    );

    request_frames(&mut pending, 8);
    assert_eq!(pending, 8, "a larger request must extend redraw budget");

    request_frames(&mut pending, 4);
    assert_eq!(pending, 8, "coalescing must retain the maximum request");

    let coordinator = include_str!("../../app/render_coordinator.rs");
    assert!(coordinator.contains("*pending = (*pending).max(frames);"));
    for request in [
        "request_frames(&mut self.state_mut().viewport_requests, frames);",
        "request_frames(&mut self.state_mut().asset_preview_requests, frames);",
        "request_frames(&mut self.state_mut().game_view_requests, frames);",
    ] {
        assert!(
            coordinator.contains(request),
            "coordinator request API must coalesce through `{request}`"
        );
    }

    let mut single = 1;
    consume_frame_request(&mut single, false);
    assert_eq!(single, 0, "an idle surface consumes one requested frame");
    consume_frame_request(&mut single, false);
    assert_eq!(single, 0, "frame request consumption must not underflow");

    let mut continuous = 5;
    consume_frame_request(&mut continuous, true);
    assert_eq!(
        continuous, 5,
        "continuous rendering must retain explicit pending demand"
    );

    let surfaces = include_str!("../../app/render_coordinator/surfaces.rs");
    assert_eq!(
        surfaces
            .matches("consume_frame_request(frame_requests, drive_continuously);")
            .count(),
        3,
        "every visible surface driver must share request consumption semantics"
    );
}
