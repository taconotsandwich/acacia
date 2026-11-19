use super::*;
use crate::editor_services::EditorServices;
use crate::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
    fixture::{MANAGED_TEST_LOCK, build_fixture_assembly, managed_editor_dir},
};
use crate::session_thread::state::SessionState;

fn window_state() -> SessionState {
    let (_, logs) = acacia_console::LogCollector::channel();
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    let renderer = || ViewportRenderer::new_without_gpu(1, 1);
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    let renderer = || ViewportRenderer::new(1, 1);
    SessionState::live(
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(EditorSession::new())),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            renderers: VisibleRenderers {
                viewport: renderer(),
                asset_preview: renderer(),
                game_view: renderer(),
            },
            thumbnail_renderer: renderer(),
            logs,
        })
        .unwrap(),
    )
}

#[test]
fn on_update_runs_only_when_overridden_at_its_interval() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("updates.txt");
    let source = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("default")]
public sealed class DefaultWindow : EditorWindow
{
    protected override void OnUpdate() => System.IO.File.AppendAllText(MARKER, "default\n");
}
public abstract class FastBase : EditorWindow
{
    protected FastBase() { UpdateInterval = System.TimeSpan.FromMilliseconds(25); }
    protected override void OnUpdate() => System.IO.File.AppendAllText(MARKER, "fast\n");
}
[EditorWindow("fast")] public sealed class FastWindow : FastBase { }
[EditorWindow("quiet")] public sealed class QuietWindow : EditorWindow { }
public static class Runtime
{
    [OnCodeInitializing]
    private static void Register() => EditorWindowRegistry.Register(
        new EditorWindowDescriptor("generic", "Generic", "Tests", DockArea.Right), () => new Generic<int>());
    private sealed class Generic<T> : FastBase { }
}
"#
    .replace(
        "MARKER",
        &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
    );
    let assembly = build_fixture_assembly(
        &managed_editor_dir(),
        fixture.path(),
        &[("Updates.cs", &source)],
    );
    let mut state = window_state();
    let services = state.services().unwrap().clone();
    let declarations = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            declarations,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    let show = |id: &str| {
        services.dock().borrow_mut().open_or_select_panel(id);
        services.sync_extension_windows();
    };
    let drain = || {
        let text = std::fs::read_to_string(&marker).unwrap_or_default();
        std::fs::write(&marker, "").unwrap();
        text
    };
    let now = Instant::now();
    let feed = Arc::new(SessionFeed::default());
    let mut pump = Pump::new(feed.clone(), services.session().borrow().snapshot_handle());
    let wakes = Arc::new(Wakes::default());
    pump.run_frames(TICK, Waker::from(wakes.clone()));
    let mut step = |millis| {
        let published = services
            .session()
            .borrow()
            .snapshot_handle()
            .read()
            .snapshot;
        let tick = state
            .tick_at(&published, now + Duration::from_millis(millis))
            .unwrap();
        pump.ticked(Some(tick), state.dock_view());
        let _ = feed.take();
        (wakes.count(), feed.revision())
    };
    show("default");
    let idle = step(0);
    assert_eq!(step(99), idle, "a not-yet-due update wakes nobody");
    assert!(drain().is_empty());
    assert_eq!(
        step(100),
        (idle.0 + 1, idle.1),
        "a due callback requests a frame without snapshot news"
    );
    assert_eq!(drain(), "default\n", "the default interval is 100 ms");
    step(101);
    assert!(drain().is_empty());
    show("fast");
    step(101);
    step(125);
    assert!(drain().is_empty());
    step(126);
    assert_eq!(
        drain(),
        "fast\n",
        "an inherited override uses the custom interval"
    );
    step(226);
    assert_eq!(
        drain(),
        "fast\n",
        "a late tick runs once without catching up"
    );
    show("quiet");
    let quiet = step(1000);
    assert_eq!(
        step(1100),
        quiet,
        "a window without an override adds no timed frame request"
    );
    assert!(
        drain().is_empty(),
        "hidden overrides and visible quiet windows do not update"
    );
    show("default");
    step(2000);
    step(2099);
    assert!(drain().is_empty());
    step(2100);
    assert_eq!(
        drain(),
        "default\n",
        "showing a window starts a fresh interval"
    );
    show("generic");
    step(2200);
    step(2225);
    assert_eq!(
        drain(),
        "fast\n",
        "private closed generic runtime windows use generated override metadata"
    );
}
