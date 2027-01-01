//! Presentation through the session thread unmounts a surface whose canvas
//! disappears even while another surface stays mounted on screen.

use std::any::Any;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_editor::panels::{INSPECTOR, VIEWPORT};
use acacia_events::EngineEventQueue;
use acacia_ui_api::{UICommandError, UIDocumentInstanceId};
use acacia_ui_mount::{MountedUIInstance, UIDocumentStore};

use super::frames::live_session;
use super::{OverlayCanvasMap, SessionHandle};
use crate::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
    fixture::{MANAGED_TEST_LOCK, build_fixture_assembly, managed_editor_dir},
};
use crate::presentation::{
    EditorDomForward, EditorDomForwarder, EditorDomOp, EditorDomProxy, PresentationEndpoint, PresentationPayload,
    PresentationProvider, PresentationUIEvent,
};

#[derive(Default)]
struct TestPresentation(EditorDomProxy);

const TEST_PRESENTATION: PresentationProvider = PresentationProvider {
    create: || Rc::new(TestPresentation::default()),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TEST_PRESENTATION);
}

impl PresentationEndpoint for TestPresentation {
    fn bind(&self) -> Box<dyn Any> {
        Box::new(())
    }

    fn receive(&self, payload: PresentationPayload) {
        self.0.receive(
            *payload
                .downcast::<EditorDomForward>()
                .expect("test presentation receives EditorDomForward"),
        );
    }

    fn take(&self) -> Vec<EditorDomOp> {
        self.0.take_recorded()
    }

    fn presents(&self, canvas: Entity) -> bool {
        self.0.presents(canvas)
    }

    fn document_instance(&self, canvas: Entity) -> Option<UIDocumentInstanceId> {
        self.0.document_instance(canvas)
    }

    fn root(&self, canvas: Entity) -> Option<Entity> {
        self.0.root(canvas)
    }

    fn get_element(&self, canvas: Entity, element: Entity) -> bool {
        self.0.get_element(canvas, element)
    }

    fn get_element_by_id(&self, canvas: Entity, id: &str) -> Option<Entity> {
        self.0.get_element_by_id(canvas, id)
    }

    fn record_op(&self, op: EditorDomOp) -> Result<(), UICommandError> {
        self.0.record(op)
    }

    fn take_events(&self, canvas: Entity) -> Vec<PresentationUIEvent> {
        self.0
            .take_event_wire(canvas)
            .into_iter()
            .map(|event| PresentationUIEvent {
                frame: event.frame,
                sequence: event.sequence,
                wire: event.wire,
            })
            .collect()
    }
}

const MARKUP: &str = "<!DOCTYPE html><html><body><label id=\"status\">ok</label></body></html>";

const MOUNT_SURFACES_SOURCE: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;

public static class MountState
{
    internal static EditorGui? WindowGui;
    internal static EditorDocument? WindowDoc;
    internal static EditorGui? OverlayGui;
    internal static EditorDocument? OverlayDoc;
    internal static EditorGui? SettingsGui;
    internal static EditorDocument? SettingsDoc;

    [MenuItem("Fixture/ReportMounts")]
    private static void ReportMounts()
    {
        var window = (WindowGui?.IsMounted ?? false) && (WindowDoc?.IsMounted ?? false);
        var overlay = (OverlayGui?.IsMounted ?? false) && (OverlayDoc?.IsMounted ?? false);
        var settings = (SettingsGui?.IsMounted ?? false) && (SettingsDoc?.IsMounted ?? false);
        var anyStaleDocMounted =
            (!(WindowGui?.IsMounted ?? false) && (WindowDoc?.IsMounted ?? false))
            || (!(OverlayGui?.IsMounted ?? false) && (OverlayDoc?.IsMounted ?? false))
            || (!(SettingsGui?.IsMounted ?? false) && (SettingsDoc?.IsMounted ?? false));
        System.IO.File.WriteAllText(
            MARKER,
            $"window={window} overlay={overlay} settings={settings} stale={anyStaleDocMounted}");
    }
}

[EditorWindow("fixture.mount-window", DisplayName = "Mount Window")]
public sealed class MountWindow : EditorWindow
{
    protected override void CreateGui(EditorGui gui)
    {
        MountState.WindowGui = gui;
        gui.Mounted += doc => MountState.WindowDoc = doc;
        gui.Load("assets/editor/MountWindow.html");
    }
}

[Overlay("fixture.mount-overlay", DisplayName = "Mount Overlay", DefaultDisplay = true)]
public sealed class MountOverlay : EditorOverlay
{
    protected override void CreatePanelContent(EditorGui gui)
    {
        MountState.OverlayGui = gui;
        gui.Mounted += doc => MountState.OverlayDoc = doc;
        gui.Load("assets/editor/MountOverlay.html");
    }
}

[SettingsPage("Project/MountPage")]
public sealed class MountSettingsPage : SettingsPage
{
    protected override void CreateGui(EditorGui gui)
    {
        MountState.SettingsGui = gui;
        gui.Mounted += doc => MountState.SettingsDoc = doc;
        gui.Load("assets/editor/MountSettings.html");
    }
}
"#;

fn mount_canvas(world: &mut World, forwarder: &mut EditorDomForwarder) -> Entity {
    let canvas = world.spawn();
    let doc = Arc::new(acacia_editor_test_support::ui_documents::document(MARKUP));
    let instance = MountedUIInstance::mount(world, canvas, doc, None);
    world.resource_mut::<UIDocumentStore>().insert(canvas, instance);
    forwarder.present(canvas);
    canvas
}

fn presentation_world() -> (World, EditorDomForwarder) {
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(EngineEventQueue::new());
    (world, EditorDomForwarder::default())
}

fn read_mounts(handle: &SessionHandle, marker: &std::path::Path) -> String {
    handle
        .with_services(|services| {
            services
                .execute_extension_command("menu:Fixture/ReportMounts")
                .map_err(|error| error.to_string())
        })
        .expect("session thread answers")
        .expect("report mounts runs");
    std::fs::read_to_string(marker).expect("marker written")
}

#[test]
fn window_and_overlay_unmount_while_another_surface_stays_mounted() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("mounts.txt");
    let source = MOUNT_SURFACES_SOURCE.replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap());
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &[("MountSurfaces.cs", &source)]);
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();

    handle
        .with_services(move |services| {
            let declarations = CoreClrDeclarationProducer
                .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
                .map_err(|error| error.to_string())?;
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    declarations,
                    ExtensionProvider::CoreClr,
                ))
                .map_err(|error| error.to_string())?;
            {
                let mut dock = services.dock().borrow_mut();
                dock.open_or_select_panel("fixture.mount-window");
                dock.open_or_select_panel(VIEWPORT);
            }
            services.sync_extension_windows();
            services.sync_viewport_overlays();
            Ok::<_, String>(())
        })
        .expect("session thread answers")
        .expect("extensions installed");

    let (mut world, mut forwarder) = presentation_world();
    let window_canvas = mount_canvas(&mut world, &mut forwarder);
    let overlay_canvas = mount_canvas(&mut world, &mut forwarder);
    let windows: BTreeMap<_, _> = [("fixture.mount-window".into(), window_canvas)].into();
    let overlays: OverlayCanvasMap = [(
        VIEWPORT.into(),
        [("fixture.mount-overlay".into(), overlay_canvas)].into(),
    )]
    .into();

    let initial = forwarder.forward(&world).expect("initial mount delivery");
    assert!(initial.mounts_changed());
    handle
        .present(Some(Box::new(initial)), windows.clone(), overlays.clone(), None)
        .expect("initial presentation taken");
    assert_eq!(
        read_mounts(&handle, &marker),
        "window=True overlay=True settings=False stale=False"
    );

    forwarder.withdraw(window_canvas);
    world.despawn(window_canvas);
    let window_gone = forwarder.forward(&world).expect("window unmount delivery");
    assert!(window_gone.mounts_changed());
    handle
        .present(Some(Box::new(window_gone)), BTreeMap::new(), overlays, None)
        .expect("window unmount presentation taken");
    assert_eq!(
        read_mounts(&handle, &marker),
        "window=False overlay=True settings=False stale=False",
        "window must unmount while overlay stays mounted"
    );

    let window_canvas = mount_canvas(&mut world, &mut forwarder);
    let windows: BTreeMap<_, _> = [("fixture.mount-window".into(), window_canvas)].into();
    forwarder.withdraw(overlay_canvas);
    world.despawn(overlay_canvas);
    let overlay_gone = forwarder.forward(&world).expect("overlay unmount delivery");
    assert!(overlay_gone.mounts_changed());
    handle
        .present(Some(Box::new(overlay_gone)), windows, BTreeMap::new(), None)
        .expect("overlay unmount presentation taken");
    assert_eq!(
        read_mounts(&handle, &marker),
        "window=True overlay=False settings=False stale=False",
        "overlay must unmount while window stays mounted"
    );

    thread.stop().unwrap();
}

#[test]
fn settings_page_unmounts_while_window_stays_mounted() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("mounts.txt");
    let source = MOUNT_SURFACES_SOURCE.replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap());
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &[("MountSurfaces.cs", &source)]);
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();

    let settings_instance = handle
        .with_services(move |services| {
            let declarations = CoreClrDeclarationProducer
                .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
                .map_err(|error| error.to_string())?;
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    declarations,
                    ExtensionProvider::CoreClr,
                ))
                .map_err(|error| error.to_string())?;
            {
                let mut dock = services.dock().borrow_mut();
                dock.open_or_select_panel("fixture.mount-window");
                dock.open_or_select_panel(INSPECTOR);
            }
            {
                let mut session = services.session().borrow_mut();
                session.select_project_settings();
                session.toggle_section_fold("settings-page:Project/MountPage");
            }
            services.sync_extension_windows();
            services.sync_settings_page();
            Ok::<_, String>(services.settings_page().expect("settings page shown").instance)
        })
        .expect("session thread answers")
        .expect("extensions installed");

    let (mut world, mut forwarder) = presentation_world();
    let window_canvas = mount_canvas(&mut world, &mut forwarder);
    let settings_canvas = mount_canvas(&mut world, &mut forwarder);
    let windows: BTreeMap<_, _> = [("fixture.mount-window".into(), window_canvas)].into();

    let initial = forwarder.forward(&world).expect("initial mount delivery");
    assert!(initial.mounts_changed());
    handle
        .present(
            Some(Box::new(initial)),
            windows.clone(),
            BTreeMap::new(),
            Some((settings_instance, settings_canvas)),
        )
        .expect("initial presentation taken");
    assert_eq!(
        read_mounts(&handle, &marker),
        "window=True overlay=False settings=True stale=False"
    );

    forwarder.withdraw(settings_canvas);
    world.despawn(settings_canvas);
    let settings_gone = forwarder.forward(&world).expect("settings unmount delivery");
    assert!(settings_gone.mounts_changed());
    handle
        .present(Some(Box::new(settings_gone)), windows, BTreeMap::new(), None)
        .expect("settings unmount presentation taken");
    assert_eq!(
        read_mounts(&handle, &marker),
        "window=True overlay=False settings=False stale=False",
        "settings page must unmount while window stays mounted"
    );

    thread.stop().unwrap();
}
