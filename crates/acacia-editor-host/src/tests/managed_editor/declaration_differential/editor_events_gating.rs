use super::editor_events::{install, literal, playable_services};
use super::*;
use crate::world_view::WorldView;
use acacia_editor::test_play_backend::Backend;

fn services_with_profiler_viewport() -> std::rc::Rc<crate::editor_services::EditorServices> {
    let (_, logs) = acacia_console::LogCollector::channel();
    services_with_profiler_viewport_and_logs(logs)
}

fn services_with_profiler_viewport_and_logs(
    logs: acacia_console::LogCollectorReceiver,
) -> std::rc::Rc<crate::editor_services::EditorServices> {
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
    std::rc::Rc::new(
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
    )
}

fn push_viewport_profiler_frame(services: &crate::editor_services::EditorServices, frame_number: u64) {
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
                total_us: 1_000.0,
                ..Default::default()
            });
    });
}

#[test]
fn unsubscribed_managed_code_skips_profiler_and_console_events_without_validator_storm() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("validators.txt");
    let source = format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
public static class QuietPlugin {{
    [MenuItem("Fixture/Quiet", Validate = true)]
    private static bool ValidateQuiet() {{
        System.IO.File.AppendAllText({}, "v\n");
        return true;
    }}
    [MenuItem("Fixture/Quiet")]
    private static void RunQuiet() {{}}
}}
"#,
        literal(&marker)
    );
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);
    let services = services_with_profiler_viewport();
    {
        let _host = services.extension_scope();
        install(&services, &assembly).unwrap();
        // Initial connect delivery reads menu validators once and refreshes surfaces once.
        services.deliver_editor_events();
        let initial_reads = std::fs::read_to_string(&marker).unwrap_or_default().lines().count();
        assert_eq!(initial_reads, 1);
        let initial_refreshes = services.managed_window_refreshes();

        // Push 4 profiler frames and 4 console entries with NO subscriber.
        for frame_number in 1..=4 {
            push_viewport_profiler_frame(&services, frame_number);
            services
                .session()
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::info(
                    format!("msg {frame_number}"),
                    "test",
                ));
            services.observe_profiler_events(None);
            services.deliver_editor_events();
        }
        let after_reads = std::fs::read_to_string(&marker).unwrap_or_default().lines().count();
        assert_eq!(
            after_reads, initial_reads,
            "unsubscribed console/profiler traffic must not run menu validators"
        );
        assert_eq!(
            services.managed_window_refreshes(),
            initial_refreshes,
            "unsubscribed console/profiler traffic must not refresh managed windows"
        );
    }
    services.shutdown_with_host();
}

#[test]
fn subscribed_console_and_profiler_handlers_avoid_refreshes_unless_writing_and_skip_backlog() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let events_log = fixture.path().join("events.txt");
    let validators_log = fixture.path().join("validators.txt");
    let source = format!(
        r#"
using System;
using System.Globalization;
using Acacia.Editor;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Windows;

[EditorWindow("monitor")]
public sealed class MonitorWindow : EditorWindow {{
    internal static MonitorWindow? Current;
    protected override void OnEnable() => Current = this;
}}

public static class DynamicSubscriberFixture {{
    private static bool _repaintOnProfiler;
    private static readonly Action<ConsoleLogEntry> ConsoleHandler = entry =>
        System.IO.File.AppendAllText({events}, "c:" + entry.Message + "\n");
    private static readonly Action<ProfilerFrame> ProfilerHandler = frame => {{
        System.IO.File.AppendAllText({events}, "p:" + frame.FrameNumber.ToString(CultureInfo.InvariantCulture) + "\n");
        if (_repaintOnProfiler) {{
            MonitorWindow.Current?.Repaint();
        }}
    }};

    [MenuItem("Fixture/Validate", Validate = true)]
    private static bool ValidateCheck() {{
        System.IO.File.AppendAllText({validators}, "v\n");
        return true;
    }}

    [MenuItem("Fixture/Validate")]
    private static void RunCheck() {{}}

    [MenuItem("Fixture/Subscribe")]
    private static void SubscribeBoth() {{
        EditorEvents.ConsoleEntryReceived += ConsoleHandler;
        EditorEvents.ProfilerFrameReceived += ProfilerHandler;
    }}

    [MenuItem("Fixture/Unsubscribe")]
    private static void UnsubscribeBoth() {{
        EditorEvents.ConsoleEntryReceived -= ConsoleHandler;
        EditorEvents.ProfilerFrameReceived -= ProfilerHandler;
    }}

    [MenuItem("Fixture/EnableRepaint")]
    private static void EnableRepaint() => _repaintOnProfiler = true;
}}
"#,
        events = literal(&events_log),
        validators = literal(&validators_log),
    );
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);
    let services = services_with_profiler_viewport();
    let read_lines = |path: &Path| -> Vec<String> {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    };
    {
        let _host = services.extension_scope();
        install(&services, &assembly).unwrap();
        services.dock().borrow_mut().open_or_select_panel("monitor");
        services.sync_extension_windows();
        services.deliver_editor_events();

        // Step 1: backlog pushed while unsubscribed triggers nothing.
        let reads_before = read_lines(&validators_log).len();
        let refreshes_before = services.managed_window_refreshes();
        for frame in 1..=2 {
            push_viewport_profiler_frame(&services, frame);
            services
                .session()
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::info(
                    format!("backlog {frame}"),
                    "test",
                ));
            services.observe_profiler_events(None);
            services.deliver_editor_events();
        }
        assert!(read_lines(&events_log).is_empty());
        assert_eq!(read_lines(&validators_log).len(), reads_before);
        assert_eq!(services.managed_window_refreshes(), refreshes_before);

        // Step 2: subscribe dynamically via command; backlog must NOT be replayed.
        services.execute_extension_command("menu:Fixture/Subscribe").unwrap();
        services.observe_profiler_events(None);
        services.deliver_editor_events();
        assert!(
            read_lines(&events_log).is_empty(),
            "dynamic subscribe must not replay buffered backlog: {:?}",
            read_lines(&events_log)
        );

        // Step 3: with subscribers active and no handler writes, 3 ticks of profiler
        // and console events reach C# with zero validator reads and zero refreshes.
        let reads_after_sub = read_lines(&validators_log).len();
        let refreshes_after_sub = services.managed_window_refreshes();
        let repaints_before = services.extension_window_content("monitor").unwrap().repaints;
        for frame in 3..=5 {
            push_viewport_profiler_frame(&services, frame);
            services
                .session()
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::info(
                    format!("live {frame}"),
                    "test",
                ));
            services.observe_profiler_events(None);
            services.deliver_editor_events();
        }
        assert_eq!(
            read_lines(&events_log),
            ["c:live 3", "p:3", "c:live 4", "p:4", "c:live 5", "p:5"]
        );
        assert_eq!(
            read_lines(&validators_log).len(),
            reads_after_sub,
            "console/profiler handlers alone must not run menu validators"
        );
        assert_eq!(
            services.managed_window_refreshes(),
            refreshes_after_sub,
            "console/profiler handlers alone must not refresh windows"
        );
        assert_eq!(
            services.extension_window_content("monitor").unwrap().repaints,
            repaints_before
        );

        // Step 4: a handler that calls Repaint() sets take_managed_refresh and
        // updates the window on that delivery.
        services
            .execute_extension_command("menu:Fixture/EnableRepaint")
            .unwrap();
        services.deliver_editor_events();
        let refreshes_before_write = services.managed_window_refreshes();
        let repaints_before_write = services.extension_window_content("monitor").unwrap().repaints;
        push_viewport_profiler_frame(&services, 6);
        services.observe_profiler_events(None);
        services.deliver_editor_events();
        assert_eq!(services.managed_window_refreshes(), refreshes_before_write + 1);
        assert_eq!(
            services.extension_window_content("monitor").unwrap().repaints,
            repaints_before_write + 1
        );

        // Step 5: unsubscribing dynamically stops delivery and refreshes again.
        services.execute_extension_command("menu:Fixture/Unsubscribe").unwrap();
        services.deliver_editor_events();
        let count_after_unsub = read_lines(&events_log).len();
        let reads_after_unsub = read_lines(&validators_log).len();
        let refreshes_after_unsub = services.managed_window_refreshes();
        for frame in 7..=8 {
            push_viewport_profiler_frame(&services, frame);
            services
                .session()
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::info(
                    format!("ignored {frame}"),
                    "test",
                ));
            services.observe_profiler_events(None);
            services.deliver_editor_events();
        }
        assert_eq!(read_lines(&events_log).len(), count_after_unsub);
        assert_eq!(read_lines(&validators_log).len(), reads_after_unsub);
        assert_eq!(services.managed_window_refreshes(), refreshes_after_unsub);
    }
    services.shutdown_with_host();
}

#[test]
fn throwing_managed_menu_validator_is_reported_once_per_change() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let calls_log = fixture.path().join("validator_calls.txt");
    let source = format!(
        r#"
using System;
using Acacia.Editor;
using Acacia.Editor.Windows;

public static class ThrowingValidatorFixture {{
    [OnCodeInitializing]
    private static void Subscribe() {{
        EditorEvents.ConsoleEntryReceived += _ => {{}};
    }}

    [MenuItem("Fixture/Broken", Validate = true)]
    private static bool ValidateBroken() {{
        System.IO.File.AppendAllText({}, "call\n");
        throw new InvalidOperationException("validator broke");
    }}

    [MenuItem("Fixture/Broken")]
    private static void RunBroken() {{}}
}}
"#,
        literal(&calls_log)
    );
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);
    let services = std::rc::Rc::new(playable_services().unwrap());
    let calls = || std::fs::read_to_string(&calls_log).unwrap_or_default().lines().count();
    let validator_errors = || {
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.message.contains("validator broke"))
            .count()
    };
    {
        let _host = services.extension_scope();
        install(&services, &assembly).unwrap();
        // One initial read on connect, followed by several idle deliveries.
        for _ in 0..5 {
            services.deliver_editor_events();
        }
        assert_eq!(calls(), 1, "throwing validator must run once on connect");
        assert_eq!(validator_errors(), 1, "throwing validator must report once on connect");

        // One authoring change runs and reports the throwing validator once more.
        services.session().borrow_mut().create_node();
        for _ in 0..5 {
            services.deliver_editor_events();
        }
        assert_eq!(calls(), 2, "throwing validator must run once for one authoring change");
        assert_eq!(
            validator_errors(),
            2,
            "throwing validator must report once for one authoring change"
        );
    }
    services.shutdown_with_host();
}

#[test]
fn console_entry_received_throwing_and_logging_handlers_do_not_retrigger_themselves() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("reentrant.txt");
    let source = format!(
        r#"
using System;
using Acacia.Editor;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.World;
using Acacia.Engine;

public static class ReentrantConsoleFixture {{
    [OnCodeInitializing]
    private static void Subscribe() {{
        EditorEvents.ConsoleEntryReceived += entry => {{
            System.IO.File.AppendAllText({marker}, "log:" + entry.Message + "\n");
            WorldNodes.CreateNode(new NodeCreateOptions("FromConsoleHandler", NodeDimension.General));
        }};
        EditorEvents.ConsoleEntryReceived += entry => {{
            System.IO.File.AppendAllText({marker}, "throw:" + entry.Message + "\n");
            throw new InvalidOperationException("console handler exploded");
        }};
        EditorEvents.ProfilerFrameReceived += _ => {{
            WorldNodes.CreateNode(new NodeCreateOptions("FromOtherHandler", NodeDimension.General));
        }};
    }}
}}
"#,
        marker = literal(&marker),
    );
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);
    let services = services_with_profiler_viewport();
    {
        let _host = services.extension_scope();
        install(&services, &assembly).unwrap();
        // Same tick: an external console entry AND a profiler frame whose handler
        // writes to the Console outside ConsoleEntryReceived.
        services
            .session()
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::info("external 1", "test"));
        push_viewport_profiler_frame(&services, 1);
        services.observe_profiler_events(None);
        for _ in 0..4 {
            services.deliver_editor_events();
        }
        services
            .session()
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::info("external 2", "test"));
        for _ in 0..3 {
            services.deliver_editor_events();
        }
    }
    let lines: Vec<String> = std::fs::read_to_string(&marker)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        lines,
        [
            "log:external 1",
            "throw:external 1",
            "log:Create node FromOtherHandler",
            "throw:Create node FromOtherHandler",
            "log:external 2",
            "throw:external 2",
        ],
        "entries written while running ConsoleEntryReceived handlers must not retrigger them, \
         while entries written by other code in the same tick are still raised"
    );
    let messages: Vec<String> = services
        .session()
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .map(|entry| entry.message.clone())
        .collect();
    assert!(
        messages.iter().any(|m| m.contains("console handler exploded")),
        "throwing handler report must still appear in Console: {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m == "Create node FromConsoleHandler"),
        "logging handler console entry must still appear in Console: {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m == "Create node FromOtherHandler"),
        "other-code console entry must appear in Console: {messages:?}"
    );
    services.shutdown_with_host();
}

#[test]
fn console_entry_received_debug_log_does_not_loop_while_other_sources_still_raise() {
    use tracing_subscriber::layer::SubscriberExt;

    acacia_runtime::retain_managed_pinvoke_exports();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("debug_log.txt");
    let source = format!(
        r#"#define ACACIA_DEBUG
using System;
using System.Globalization;
using Acacia.Editor;
using Acacia.Editor.Diagnostics;
using Acacia.Engine;

public static class DebugLogConsoleFixture {{
    private static int _count;

    [OnCodeInitializing]
    private static void Subscribe() {{
        EditorEvents.ConsoleEntryReceived += entry => {{
            _count++;
            System.IO.File.AppendAllText(
                {marker},
                entry.Frame.ToString(CultureInfo.InvariantCulture) + "|" + entry.Message + "\n"
            );
            if (_count == 1) {{
                Debug.Log("from console debug log", "Handler");
                Debug.LogError("from console debug error", "Handler");
            }} else if (_count < 6) {{
                Debug.LogError("repeat debug error " + _count.ToString(CultureInfo.InvariantCulture), "Handler");
            }}
        }};
        EditorEvents.ProfilerFrameReceived += _ => {{
            Debug.LogError("from profiler debug error", "ProfilerHandler");
        }};
    }}
}}
"#,
        marker = literal(&marker),
    );
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);
    let (sender, logs) = acacia_console::LogCollector::channel();
    let bg_sender = sender.clone();
    let services = services_with_profiler_viewport_and_logs(logs);
    let thumbnails = crate::thumbnails::ThumbnailCache::new(|image| image);
    {
        let subscriber = tracing_subscriber::registry().with(acacia_console::ConsoleTracingLayer::new(sender));
        let _tracing = acacia_tracing_test_support::set_subscriber(subscriber);
        let _host = services.extension_scope();
        install(&services, &assembly).unwrap();
        services.session().borrow_mut().set_console_frame(19);
        services
            .session()
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::info("external 1", "test"));
        push_viewport_profiler_frame(&services, 1);
        services.observe_profiler_events(None);

        std::thread::spawn(move || {
            let bg_subscriber =
                tracing_subscriber::registry().with(acacia_console::ConsoleTracingLayer::new(bg_sender));
            let _guard = acacia_tracing_test_support::set_subscriber(bg_subscriber);
            tracing::warn!(target: "acacia::other_thread", "from other thread");
        })
        .join()
        .unwrap();

        for _ in 0..5 {
            let mut session = services.session().borrow_mut();
            let _ = services
                .background()
                .tick(&mut session, services.render(), &thumbnails, std::time::Instant::now());
            drop(session);
            services.deliver_editor_events();
        }
    }

    let heard: Vec<String> = std::fs::read_to_string(&marker)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        heard.len(),
        3,
        "only external, other-thread, and other-handler logs must raise: {heard:?}"
    );
    assert!(
        heard.iter().any(|line| line == "19|external 1"),
        "external entry must be raised with editor frame 19: {heard:?}"
    );
    assert!(
        heard
            .iter()
            .any(|line| line == "19|[ProfilerHandler] from profiler debug error category=\"ProfilerHandler\""),
        "Debug.LogError from another handler must be raised with editor frame 19: {heard:?}"
    );
    assert!(
        heard.iter().any(|line| line == "19|from other thread"),
        "tracing entry from another thread must be raised with editor frame 19: {heard:?}"
    );
    assert!(
        !heard
            .iter()
            .any(|line| line.contains("from console debug") || line.contains("repeat debug error")),
        "Debug.Log / Debug.LogError inside ConsoleEntryReceived must never loop: {heard:?}"
    );

    let snapshot = services.session().borrow().snapshot();
    for expected in [
        "[Handler] from console debug log category=\"Handler\"",
        "[Handler] from console debug error category=\"Handler\"",
    ] {
        let entry = snapshot
            .console_entries
            .iter()
            .find(|entry| entry.message == expected)
            .unwrap_or_else(|| panic!("Console must contain '{expected}'"));
        assert_eq!(
            entry.frame,
            Some(19),
            "Debug.Log entry through tracing must carry editor frame 19, not 0"
        );
    }
    services.shutdown_with_host();
}
