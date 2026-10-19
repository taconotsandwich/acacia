use acacia_editor::panels::{PanelAvailability, VIEWPORT};
use acacia_script_manifest::editor::EditorOverlayDeclaration;

use super::*;
use crate::editor_services::PresentedOverlay;

/// An `[Overlay]` whose lifecycle leaves a mark, so the test sees exactly when
/// the viewport creates and destroys it.
const OVERLAY_FIXTURE: &str = r#"
using Acacia.Editor.Viewports;

namespace AcaciaEditorHostFixture;

[Overlay("fixture.overlay.lifecycle", Title = "Lifecycle", DefaultDisplay = true)]
public sealed class LifecycleOverlay : EditorOverlay
{
    private static void Log(string message) => System.IO.File.AppendAllText(MARKER, message + "\n");

    protected override void OnCreated(Viewport viewport) => Log("created " + viewport.Id.Value);

    protected override void OnWillBeDestroyed() => Log("destroyed " + Viewport.Id.Value);
}
"#;

#[test]
fn overlay_will_be_destroyed_runs_when_the_viewport_closes() {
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
        .startup_declarations(Some(&assembly), &|_| Ok(()))
        .unwrap();
    assert_eq!(
        document.overlays,
        vec![EditorOverlayDeclaration {
            id: "fixture.overlay.lifecycle".into(),
            title: "Lifecycle".into(),
            default_display: true,
        }]
    );
    let services =
        crate::startup::tests::services_for_session(acacia_editor::session::EditorSession::new());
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
    assert_eq!(drain(), "created viewport\n");
    assert_eq!(
        services.viewport_overlays(VIEWPORT).unwrap(),
        vec![PresentedOverlay {
            id: "fixture.overlay.lifecycle".into(),
            title: "Lifecycle".into(),
            displayed: true,
            visible: true,
        }]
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
    assert!(services.viewport_overlays(VIEWPORT).unwrap().is_empty());

    shutdown_startup_session().unwrap();
    assert!(
        drain().is_empty(),
        "a destroyed overlay is not destroyed again"
    );
}
