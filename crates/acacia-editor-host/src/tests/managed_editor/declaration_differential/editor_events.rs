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
using Acacia.Editor.Windows;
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
using Acacia.Editor.Undo;
using Acacia.Editor.World;
public static class EventsFixture {{
    private static void Log(string line) => System.IO.File.AppendAllText({marker}, line + "\n");
    [OnCodeInitializing]
    private static void Subscribe() {{
        EditorEvents.PlayModeChanged += state => Log("first " + state);
        EditorEvents.PlayModeChanged += state => Log("second " + state);
        EditorEvents.WorldChanged += change =>
            Log("world " + (change.PreviousPath ?? "<null>") + " -> " + (change.CurrentPath ?? "<null>"));
        EditorEvents.HierarchyChanged += change =>
            Log("hierarchy +" + string.Join(",", change.Added)
                + " -" + string.Join(",", change.Removed)
                + " ~" + string.Join(",", change.Modified));
        EditorEvents.SelectionChanged += change =>
            Log("selection " + change.Previous.Count + " -> " + string.Join(",", change.Current));
        EditorEvents.UndoChanged += change =>
            Log("undo " + change.CanUndo + "/" + change.CanRedo
                + " " + (change.NextUndoLabel ?? "<null>")
                + "/" + (change.NextRedoLabel ?? "<null>"));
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

    // Creating a node selects it: one undoable command that changes hierarchy,
    // selection, and undo state.
    let node = handle
        .with_services(|services| {
            let mut session = services.session().borrow_mut();
            session.create_node();
            session.snapshot().nodes.last().unwrap().id.clone()
        })
        .unwrap();
    let events = read();
    let after_play = events.split_once("second Edit\n").map(|(_, rest)| rest).unwrap();
    assert_eq!(
        after_play,
        format!(
            "hierarchy +{node} - ~\n\
             selection 0 -> {node}\n\
             undo True/False Create node Node/<null>\n"
        )
    );

    // Replacing the world raises WorldChanged with previous -> current paths
    // and HierarchyChanged with previous nodes removed and new root added.
    let new_root = handle
        .with_services(|services| {
            let mut session = services.session().borrow_mut();
            session.new_world(Some("assets/worlds/next.acacia".into()));
            session.snapshot().nodes[0].id.clone()
        })
        .unwrap();
    let events = read();
    let after_create = events
        .split_once("undo True/False Create node Node/<null>\n")
        .map(|(_, rest)| rest)
        .unwrap();
    assert!(
        after_create.starts_with(&format!(
            "world assets/worlds/main.acacia -> assets/worlds/next.acacia\n\
             hierarchy +{new_root} -"
        )),
        "expected WorldChanged + HierarchyChanged payloads, got: {after_create}"
    );
    assert!(
        after_create.contains(&node),
        "old created node must appear in Removed after world replacement: {after_create}"
    );
    assert!(
        after_create.ends_with("undo False/False <null>/<null>\n"),
        "expected cleared undo payload after world replacement: {after_create}"
    );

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
    protected override void OnPostprocessAllAssets(AssetChanges changes) =>
        throw new System.InvalidOperationException("no room");
}}
public sealed class Stamp : AssetPostprocessor {{
    protected override void OnPostprocessAllAssets(AssetChanges changes) => AssetsFixture.Log("postprocess", changes);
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

/// Subscribes to `ProfilerFrameReceived` and writes every payload section.
fn profiler_events_source(marker: &Path) -> String {
    let marker = literal(marker);
    format!(
        r#"
using System.Globalization;
using Acacia.Editor;
using Acacia.Editor.Diagnostics;
public static class ProfilerEventsFixture {{
    private static void Log(string line) => System.IO.File.AppendAllText({marker}, line + "\n");
    [OnCodeInitializing]
    private static void Subscribe() {{
        EditorEvents.ProfilerFrameReceived += frame => {{
            var system = frame.Systems[0];
            var span = frame.Spans[0];
            var counter = frame.Counters[0];
            var gauge = frame.Gauges[0];
            var pass = frame.GpuPasses[0];
            Log(string.Join("|",
                frame.FrameNumber.ToString(CultureInfo.InvariantCulture),
                frame.TotalUs.ToString("0.0", CultureInfo.InvariantCulture),
                frame.DroppedSpans.ToString(CultureInfo.InvariantCulture),
                frame.Phases.UpdateUs.ToString("0.0", CultureInfo.InvariantCulture),
                frame.Phases.FixedUpdateIterations.ToString(CultureInfo.InvariantCulture),
                system.Name + ":" + system.Phase + ":" + system.ThreadIndex.ToString(CultureInfo.InvariantCulture),
                span.Name + ":" + span.Depth.ToString(CultureInfo.InvariantCulture)
                    + ":" + span.ThreadId.ToString(CultureInfo.InvariantCulture),
                counter.Name + "=" + counter.Value.ToString(CultureInfo.InvariantCulture),
                gauge.Name + "=" + gauge.Value.ToString("0.0", CultureInfo.InvariantCulture),
                pass.Name + "=" + pass.DurationUs.ToString("0.0", CultureInfo.InvariantCulture)));
        }};
    }}
}}
"#
    )
}

#[test]
fn profiler_frame_received_reaches_managed_subscribers_without_profiler_panel() {
    use crate::world_view::WorldView;
    use std::time::Duration;

    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("profiler.txt");
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &profiler_events_source(&marker));
    let mut viewport = crate::test_support::world_view::TestWorldView::new(1, 1);
    viewport
        .reload_world(&acacia_node::NodeFile {
            header: acacia_node::NodeHeader {
                id: uuid::Uuid::new_v4(),
                name: "World".into(),
                format_version: acacia_node::NODE_FILE_FORMAT,
                settings: acacia_node::NodeSettings::default(),
            },
            nodes: vec![acacia_node::NodeData {
                id: uuid::Uuid::new_v4(),
                name: "World".into(),
                order: 0,
                parent: None,
                dimension: Some("3d".into()),
                transform_3d: Some(acacia_node::TransformData3D::default()),
                transform_2d: None,
                components: acacia_binary::Table::new(),
                scripts: acacia_binary::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        })
        .unwrap();
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = std::rc::Rc::new(
        crate::editor_services::EditorServices::new(crate::editor_services::EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(acacia_editor::test_play_backend::session(
                Backend::default(),
            ))),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(crate::world_view::WorldViews {
                viewport: Box::new(viewport),
                asset_preview: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
                game_view: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
                thumbnails: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
            }),
            logs,
        })
        .unwrap(),
    );
    assert!(!services.dock().borrow().is_profiler_visible());

    let push_frame = |frame_number: u64| {
        services.render().with_viewport(|viewport| {
            let world = viewport.world_mut().expect("fixture viewport has a world");
            if world.get_resource::<acacia_app::ProfilerStateRes>().is_none() {
                world.insert_resource(acacia_app::ProfilerConfigRes(acacia_profiler::ProfilerConfig::default()));
                world.insert_resource(acacia_app::ProfilerStateRes(
                    acacia_profiler::ProfilerState::with_target(64, acacia_profiler::ProfilerTarget::EditorViewport),
                ));
            }
            world
                .resource_mut::<acacia_app::ProfilerStateRes>()
                .0
                .push(acacia_profiler::ProfilerFrame {
                    frame_number,
                    total_us: 2_500.0,
                    dropped_spans: 1,
                    phases: acacia_profiler::PhaseTimings {
                        update: Duration::from_micros(1_200),
                        fixed_update_iterations: 2,
                        ..Default::default()
                    },
                    systems: vec![acacia_profiler::SystemTiming {
                        name: "movement".into(),
                        phase: "Update".into(),
                        start_us: 100.0,
                        duration_us: 400.0,
                        thread_index: 1,
                        exclusive: false,
                    }],
                    spans: vec![acacia_profiler::SpanRecord {
                        name: "physics".into(),
                        start_us: 50.0,
                        duration_us: 200.0,
                        depth: 2,
                        thread_id: 7,
                    }],
                    counters: vec![acacia_profiler::CounterRecord {
                        name: "draws".into(),
                        value: 19,
                    }],
                    gauges: vec![acacia_profiler::GaugeRecord {
                        name: "fps".into(),
                        value: 60.5,
                    }],
                    gpu_passes: vec![acacia_profiler::GpuPassTiming {
                        name: "main".into(),
                        duration_us: 320.5,
                    }],
                });
        });
    };

    // Frame 10 existed before extensions loaded and must not replay on connect.
    push_frame(10);
    {
        let _host = services.extension_scope();
        install(&services, &assembly).unwrap();
        services.observe_profiler_events(None);
        services.deliver_editor_events();
        assert_eq!(std::fs::read_to_string(&marker).unwrap_or_default(), "");

        push_frame(11);
        services.observe_profiler_events(None);
        services.deliver_editor_events();
    }

    let lines: Vec<String> = std::fs::read_to_string(&marker)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        lines,
        ["11|2500.0|1|1200.0|2|movement:Update:1|physics:2:7|draws=19|fps=60.5|main=320.5"]
    );
    services.shutdown_with_host();
}
