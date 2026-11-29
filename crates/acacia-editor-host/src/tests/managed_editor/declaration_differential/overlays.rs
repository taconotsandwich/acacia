use acacia_editor::panels::{PanelAvailability, VIEWPORT};
use acacia_script_manifest::editor::EditorOverlayDeclaration;

use super::*;
use crate::editor_services::PresentedOverlay;

/// An `[Overlay]` whose lifecycle leaves a mark, so the test sees exactly when
/// the viewport creates it, builds its panel content and destroys it.
const OVERLAY_FIXTURE: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Viewports;

namespace AcaciaEditorHostFixture;

[Overlay("fixture.overlay.lifecycle", Title = "Lifecycle", DefaultDisplay = true)]
public sealed class LifecycleOverlay : EditorOverlay
{
    private static void Log(string message) => System.IO.File.AppendAllText(MARKER, message + "\n");

    protected override void OnCreated(Viewport viewport) => Log("created " + viewport.Id.Value);

    protected override void CreatePanelContent(EditorGui gui)
    {
        Log("panel " + Viewport.Id.Value);
        gui.Load("assets/editor/Lifecycle.html");
    }

    protected override void OnWillBeDestroyed() => Log("destroyed " + Viewport.Id.Value);
}
"#;

#[test]
fn overlay_will_be_destroyed_runs_when_the_viewport_closes() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("overlays.txt");
    let source = OVERLAY_FIXTURE.replace(
        "MARKER",
        &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
    );
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);
    let drain = || {
        let value = std::fs::read_to_string(&marker).unwrap_or_default();
        write(&marker, "");
        value
    };

    let document = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    assert_eq!(
        document
            .overlays
            .iter()
            .filter(|overlay| overlay.id == "fixture.overlay.lifecycle")
            .cloned()
            .collect::<Vec<_>>(),
        vec![EditorOverlayDeclaration {
            id: "fixture.overlay.lifecycle".into(),
            title: "Lifecycle".into(),
            default_display: true,
        }]
    );
    let services = crate::editor_services::fixture::services_for_session(
        acacia_editor::session::EditorSession::new(),
    );
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    assert!(services.dock().borrow().is_panel_mounted(VIEWPORT));
    assert!(
        drain().is_empty(),
        "declaring an overlay runs none of its code"
    );

    assert!(!services.viewport_overlays_settled());
    services.sync_viewport_overlays();
    assert!(services.viewport_overlays_settled());
    assert_eq!(
        drain(),
        "created viewport\npanel viewport\n",
        "the panel content is built once, after OnCreated"
    );
    let presented = services
        .viewport_overlays()
        .into_iter()
        .filter(|overlay| overlay.id == "fixture.overlay.lifecycle")
        .collect::<Vec<_>>();
    assert_eq!(
        presented,
        vec![PresentedOverlay {
            viewport: VIEWPORT.into(),
            id: "fixture.overlay.lifecycle".into(),
            title: "Lifecycle".into(),
            instance: presented[0].instance,
            document: Some("assets/editor/Lifecycle.html".into()),
            repaints: 0,
            displayed: true,
            visible: true,
        }]
    );
    services.sync_viewport_overlays();
    assert!(
        drain().is_empty(),
        "a settled viewport builds no panel content again"
    );

    let core = acacia_engine_packages::resolve_engine_packages(Vec::<&str>::new()).unwrap();
    services
        .dock()
        .borrow_mut()
        .set_panel_availability(PanelAvailability::for_packages(&core));
    assert!(!services.dock().borrow().is_panel_mounted(VIEWPORT));
    assert!(!services.viewport_overlays_settled());
    services.sync_viewport_overlays();
    assert_eq!(drain(), "destroyed viewport\n");
    assert!(services.viewport_overlays().is_empty());

    shutdown_startup_session().unwrap();
    assert!(
        drain().is_empty(),
        "a destroyed overlay is not destroyed again"
    );
}

/// Hiding an overlay is kept for the project in the user's editor state, not
/// in the project, and still holds when the project's session loads again.
#[test]
fn overlay_display_choice_is_kept_for_the_project_outside_it() {
    crate::initialize_editor_registry();
    use crate::{
        editor_services::{EditorServiceInputs, EditorServices},
        test_support::world_view::TestWorldView,
    };
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("overlays.txt");
    let source = OVERLAY_FIXTURE.replace(
        "MARKER",
        &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
    );
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);
    let state = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(state.path());
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    let open = || {
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        let mut editor = acacia_editor::state::EditorState::default();
        editor.set_project("overlays", root.display().to_string(), "Loaded");
        let (_, logs) = acacia_console::LogCollector::channel();
        let services = std::rc::Rc::new(
            EditorServices::new(EditorServiceInputs {
                session: std::rc::Rc::new(std::cell::RefCell::new(
                    acacia_editor::session::EditorSession::from_state(editor),
                )),
                managed_editor: Default::default(),
                dock: acacia_editor::dock::controller::DockState::with_paths(paths.clone()),
                world_views: Some(crate::world_view::WorldViews {
                    viewport: Box::new(TestWorldView::new(1, 1)),
                    asset_preview: Box::new(TestWorldView::new(1, 1)),
                    game_view: Box::new(TestWorldView::new(1, 1)),
                    thumbnails: Box::new(TestWorldView::new(1, 1)),
                }),
                logs,
            })
            .unwrap(),
        );
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
        services.sync_viewport_overlays();
        services
    };

    let services = open();
    let shown = |services: &EditorServices| {
        services
            .viewport_overlays()
            .iter()
            .filter(|overlay| overlay.id == "fixture.overlay.lifecycle")
            .map(|overlay| (overlay.displayed, overlay.shown()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        shown(&services),
        [(true, true)],
        "DefaultDisplay shows it on first open"
    );
    services
        .set_overlay_displayed("fixture.overlay.lifecycle", false)
        .unwrap();
    assert_eq!(shown(&services), [(false, false)]);
    assert!(
        services
            .set_overlay_displayed("fixture.overlay.missing", false)
            .is_err()
    );
    let saved = paths.viewport_overlays_file(&root);
    assert!(
        saved.is_file(),
        "the choice is saved at {}",
        saved.display()
    );
    assert!(saved.starts_with(paths.project_state_dir(&root)));
    assert!(
        !saved.starts_with(&root),
        "the choice stays out of the project"
    );
    drop(services);
    shutdown_startup_session().unwrap();

    let services = open();
    assert_eq!(
        shown(&services),
        [(false, false)],
        "the choice holds when the project's session loads again"
    );
    drop(services);
    shutdown_startup_session().unwrap();
}
