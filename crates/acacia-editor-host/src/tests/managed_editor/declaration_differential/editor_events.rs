use super::*;
use crate::session_thread::SessionThread;
use acacia_editor::test_play_backend::Backend;
use acacia_editor_protocol::routes::PlayAction;

/// Services over a world the test backend can play, with that backend in
/// place of the play child the services start with.
pub(super) fn playable_services()
-> Result<crate::editor_services::EditorServices, Box<dyn std::error::Error + Send + Sync>> {
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::test_play_backend::session(
        Backend::default(),
    ));
    services
        .session()
        .borrow_mut()
        .install_play_backend(Backend::default())?;
    std::rc::Rc::try_unwrap(services).map_err(|_| "unexpected fixture service owner".into())
}

pub(super) fn install(services: &crate::editor_services::EditorServices, assembly: &Path) -> Result<(), String> {
    let document = CoreClrDeclarationProducer
        .startup_declarations(Some(assembly), None, &[], &|_| Ok(()))
        .map_err(|error| error.to_string())?;
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::CoreClr,
        ))
        .map_err(|error| error.to_string())
}

pub(super) fn literal(path: &Path) -> String {
    serde_json::to_string(path.to_str().unwrap()).unwrap()
}

#[test]
fn extension_command_runs_during_play() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("play.txt");
    let assembly = build_fixture_assembly(
        &dotnet,
        fixture.path(),
        &format!(
            r#"
using Acacia.Editor;
public static class PlayCommand {{
    [MenuItem("Fixture/Log Play State")]
    private static void Log() =>
        System.IO.File.WriteAllText({}, EditorApplication.PlayModeState.ToString());
}}
"#,
            literal(&marker)
        ),
    );
    let services = std::rc::Rc::new(playable_services().unwrap());
    install(&services, &assembly).unwrap();
    services.play_presentation().enter(None).unwrap();

    services
        .execute_extension_command("menu:Fixture/Log Play State")
        .unwrap();

    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "Playing");
    services.play_presentation().exit().unwrap();
    services.shutdown_with_host();
}

/// Play-mode hooks, two `PlayModeChanged` handlers that must run in the
/// order they subscribed, and selection and undo handlers, all writing one
/// line each to the marker.
fn events_source(marker: &Path) -> String {
    let marker = literal(marker);
    format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.World;
public static class EventsFixture {{
    private static void Log(string line) => System.IO.File.AppendAllText({marker}, line + "\n");
    [OnCodeInitializing]
    private static void Subscribe() {{
        EditorEvents.PlayModeChanged += state => Log("first " + state);
        EditorEvents.PlayModeChanged += state => Log("second " + state);
        EditorEvents.SelectionChanged += change =>
            Log("selection " + change.Previous.Count + " -> " + string.Join(",", change.Current));
        EditorEvents.UndoChanged += () => Log("undo");
    }}
    [OnExitingEditMode] private static void ExitingEdit() => Log("exiting edit mode " + EditorApplication.PlayModeState);
    [OnExitingPlayMode] private static void ExitingPlay() => Log("exiting play mode " + EditorApplication.PlayModeState);
    [OnEnteringEditMode] private static void EnteringEdit() => Log("entering edit mode " + EditorApplication.PlayModeState);
}}
"#
    )
}

#[test]
fn play_mode_hooks_and_editor_events_run_in_order_on_the_session_thread() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("events.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &events_source(&marker));
    let thread = SessionThread::spawn_services(playable_services).unwrap();
    let handle = thread.handle();
    handle
        .with_services(move |services| install(services, &assembly))
        .unwrap()
        .unwrap();
    let read = || std::fs::read_to_string(&marker).unwrap_or_default();
    assert_eq!(read(), "", "nothing changed since the extensions loaded");

    handle
        .with_services(|services| {
            services
                .play_presentation()
                .apply(None, PlayAction::Enter)
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .unwrap()
        .unwrap();
    assert_eq!(read(), "exiting edit mode Edit\nfirst Playing\nsecond Playing\n");

    handle
        .with_services(|services| {
            services
                .play_presentation()
                .apply(None, PlayAction::Stop)
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .unwrap()
        .unwrap();
    assert_eq!(
        read(),
        "exiting edit mode Edit\nfirst Playing\nsecond Playing\n\
         exiting play mode Playing\nentering edit mode Edit\nfirst Edit\nsecond Edit\n"
    );

    // Creating a node selects it: one undoable command that changes the
    // selection, so one SelectionChanged and one UndoChanged.
    let node = handle
        .with_services(|services| {
            let mut session = services.session().borrow_mut();
            session.create_node();
            session.snapshot().nodes.last().unwrap().id.clone()
        })
        .unwrap();
    let events = read();
    let after_play = events.split_once("second Edit\n").map(|(_, rest)| rest).unwrap();
    assert_eq!(after_play, format!("selection 0 -> {node}\nundo\n"));

    thread.stop().unwrap();
}

/// Two asset postprocessors, one that throws, and an `AssetsChanged`
/// handler, the others writing one line each to the marker.
fn assets_source(marker: &Path) -> String {
    let marker = literal(marker);
    format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Assets;
using System.Linq;
public static class AssetsFixture {{
    internal static void Log(string what, AssetChanges changes) =>
        System.IO.File.AppendAllText(
            {marker},
            what + " " + string.Join(",", changes.Changes.Select(change =>
                change.Kind + ":" + change.Asset + ":" + change.Path + ":" + change.OldPath)) + "\n");
    [OnCodeInitializing]
    private static void Subscribe() => EditorEvents.AssetsChanged += changes => Log("changed", changes);
}}
public sealed class Refuse : AssetPostprocessor {{
    public override void OnPostprocessAllAssets(AssetChanges changes) =>
        throw new System.InvalidOperationException("no room");
}}
public sealed class Stamp : AssetPostprocessor {{
    public override void OnPostprocessAllAssets(AssetChanges changes) => AssetsFixture.Log("postprocess", changes);
}}
"#
    )
}

#[test]
fn asset_postprocessors_run_before_assets_changed_on_the_session_thread() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("assets.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &assets_source(&marker));
    let thread = SessionThread::spawn_services(playable_services).unwrap();
    let handle = thread.handle();
    handle
        .with_services(move |services| install(services, &assembly))
        .unwrap()
        .unwrap();
    let (imported, removed) = (acacia_core::AssetId::new(), acacia_core::AssetId::new());
    let moved = acacia_core::AssetId::new();

    let console = handle
        .with_services(move |services| {
            services.postprocess_assets(crate::import_watcher::ImportedAssetChanges {
                events: vec![
                    crate::import_watcher::AssetChangeEvent::imported(imported, "assets/imported.test"),
                    crate::import_watcher::AssetChangeEvent::deleted(removed, "assets/deleted.test"),
                    crate::import_watcher::AssetChangeEvent::moved(moved, "assets/new.test", "assets/old.test"),
                ],
            });
            services
                .session()
                .borrow()
                .snapshot()
                .console_entries
                .iter()
                .filter(|entry| entry.source == "assets")
                .map(|entry| entry.message.clone())
                .collect::<Vec<_>>()
        })
        .unwrap();

    assert_eq!(console, ["Asset postprocessor Refuse failed: no room"]);
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        format!(
            "postprocess Imported:{imported}:assets/imported.test:,Deleted:{removed}:assets/deleted.test:,Moved:{moved}:assets/new.test:assets/old.test\nchanged Imported:{imported}:assets/imported.test:,Deleted:{removed}:assets/deleted.test:,Moved:{moved}:assets/new.test:assets/old.test\n"
        )
    );
    thread.stop().unwrap();
}

/// Subscribes to `ConsoleEntryReceived` and writes one line per entry.
fn console_events_source(marker: &Path) -> String {
    let marker = literal(marker);
    format!(
        r#"
using System.Globalization;
using Acacia.Editor;
using Acacia.Editor.Diagnostics;
public static class ConsoleEventsFixture {{
    private static void Log(string line) => System.IO.File.AppendAllText({marker}, line + "\n");
    [OnCodeInitializing]
    private static void Subscribe() {{
        EditorEvents.ConsoleEntryReceived += entry =>
            Log(string.Join("|",
                entry.Id.ToString(CultureInfo.InvariantCulture),
                entry.Timestamp.ToString("O", CultureInfo.InvariantCulture),
                entry.Frame.ToString(CultureInfo.InvariantCulture),
                entry.Level.ToString(),
                entry.Category,
                entry.Source,
                entry.Message,
                entry.StackTrace ?? "<none>"));
    }}
}}
"#
    )
}

#[test]
fn console_entry_received_reaches_managed_subscribers_with_recorded_fields() {
    use std::time::{Duration, UNIX_EPOCH};

    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("console.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &console_events_source(&marker));
    let services = std::rc::Rc::new(playable_services().unwrap());
    let stamped = UNIX_EPOCH + Duration::new(1_792_454_400, 0);
    {
        let _host = services.extension_scope();
        install(&services, &assembly).unwrap();
        let mut play_error = acacia_editor::state::ConsoleEntry::error("boom", "gameplay")
            .with_timestamp(stamped)
            .with_frame(14)
            .with_stack_trace(Some("at Update() in Game.cs:19".into()));
        play_error.instance = Some("client".into());
        {
            let mut session = services.session().borrow_mut();
            session.set_console_frame(5);
            session.push_console_entry(
                acacia_editor::state::ConsoleEntry::warn("watch out", "diagnostics").with_timestamp(stamped),
            );
            session.push_console_entry(play_error);
        }
        services.deliver_editor_events();
    }

    let lines: Vec<String> = std::fs::read_to_string(&marker)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        lines,
        [
            "1|2026-10-20T00:00:00.0000000+00:00|5|Warning|diagnostics|editor|watch out|<none>",
            "2|2026-10-20T00:00:00.0000000+00:00|14|Error|gameplay|client|boom|at Update() in Game.cs:19",
        ]
    );
    services.shutdown_with_host();
}
