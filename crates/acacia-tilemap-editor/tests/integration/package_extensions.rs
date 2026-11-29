use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_host::editor_services::EditorServices;
use acacia_editor_host::editor_services::fixture::services_for_session;
use acacia_editor_host::managed_editor::fixture::{MANAGED_TEST_LOCK, managed_editor_dir};
use acacia_editor_host::thumbnails::ThumbnailCache;
use serde_json::json;

const OVERLAY: &str = "acacia.tilemap3d.palette";
const TOOL: &str = "acacia.tilemap3d.paint";

fn set_enabled(session: &mut EditorSession, enabled: &[&str]) {
    let request = serde_json::from_value(json!({
        "api": "Acacia.Editor.Packages.EnginePackages.SetEnabled",
        "arguments": {"enabled": enabled},
    }))
    .unwrap();
    let result = EditorHost::new().dispatch(session, request);
    assert!(result.is_success(), "{result:?}");
}

/// Whether the loaded extensions declare the Tilemap3D overlay and tool.
fn tilemap_surfaces(services: &EditorServices) -> (bool, bool) {
    let declarations = services.managed_editor().borrow();
    (
        declarations
            .overlays
            .iter()
            .any(|overlay| overlay.id == OVERLAY),
        declarations.tools.iter().any(|tool| tool.id == TOOL),
    )
}

/// Run the frame's background tick and extension step until the
/// extensions load again.
fn tick_until_extensions_reload<I: Clone>(
    services: &Rc<EditorServices>,
    thumbnails: &ThumbnailCache<I>,
) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        assert!(
            Instant::now() < deadline,
            "the package change never reloaded the editor extensions"
        );
        let mut update = services.background().tick(
            &mut services.session().borrow_mut(),
            services.render(),
            thumbnails,
            Instant::now(),
        );
        update.builds.complete_extensions(services);
        if update.builds.declarations.is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn changing_enabled_packages_reloads_their_editor_surfaces() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    managed_editor_dir();
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("project");
    let (mut session, _) =
        EditorSession::create_project(&project, Some("sample-core".into())).unwrap();
    set_enabled(&mut session, &["acacia-ui"]);
    let services = services_for_session(session);
    services.initialize_extensions(true).unwrap();
    let thumbnails = ThumbnailCache::new(|image| image);
    assert_eq!(tilemap_surfaces(&services), (false, false));

    set_enabled(
        &mut services.session().borrow_mut(),
        &["acacia-tilemap3d", "acacia-ui"],
    );
    tick_until_extensions_reload(&services, &thumbnails);
    assert_eq!(
        tilemap_surfaces(&services),
        (true, true),
        "enabling the package registers its surfaces without a build"
    );

    set_enabled(&mut services.session().borrow_mut(), &["acacia-ui"]);
    tick_until_extensions_reload(&services, &thumbnails);
    assert_eq!(
        tilemap_surfaces(&services),
        (false, false),
        "disabling the package retires its surfaces"
    );
    services.shutdown_with_host();
}
