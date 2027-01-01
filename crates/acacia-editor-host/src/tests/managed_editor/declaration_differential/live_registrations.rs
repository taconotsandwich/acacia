use acacia_editor::panels::VIEWPORT;

use super::*;
use crate::managed_editor::presentation::EditorDeclarationSnapshot;

const LIVE_REGISTRATIONS_FIXTURE: &str = r#"
using System;
using System.Collections.Generic;
using Acacia.Editor;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;

namespace AcaciaEditorHostFixture;

public sealed class LiveRegisteredWindow : EditorWindow { }

public sealed class LiveRegisteredOverlay : EditorOverlay
{
    protected override void CreatePanelContent(EditorGui gui) => gui.Load("assets/editor/LiveOverlay.html");
}

public static class LiveRegistrationsPlugin
{
    private static readonly List<IDisposable> Handles = new();

    [MenuItem("Fixture/Add Live")]
    private static void AddLive()
    {
        Handles.Add(
            EditorCommandRegistry.Register(
                new CommandDescriptor("fixture.live.cmd", "Live Command", "Fixture", ""),
                _ => System.IO.File.WriteAllText(MARKER, "ran")
            )
        );
        Handles.Add(
            EditorCommandRegistry.RegisterMenuItem(new MenuItemDescriptor("Fixture/Live Item", "fixture.live.cmd", 0))
        );
        Handles.Add(EditorCommandRegistry.RegisterShortcut(new ShortcutBinding("fixture.live.cmd", "Ctrl+Shift+L")));
        Handles.Add(
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor("fixture.live.window", "Live Window", "Fixture", DockArea.Right),
                () => new LiveRegisteredWindow()
            )
        );
        Handles.Add(
            EditorOverlayRegistry.Register(
                new EditorOverlayDescriptor("fixture.live.overlay", "Live Overlay", DefaultDisplay: true),
                () => new LiveRegisteredOverlay()
            )
        );
    }

    [MenuItem("Fixture/Remove Live")]
    private static void RemoveLive()
    {
        for (var i = Handles.Count - 1; i >= 0; i--)
        {
            Handles[i].Dispose();
        }

        Handles.Clear();
    }
}
"#;

#[test]
fn runtime_registrations_reach_host_and_unregister_without_reload() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("live.txt");
    let source =
        LIVE_REGISTRATIONS_FIXTURE.replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap());
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);

    let document = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services.sync_viewport_overlays();

    services.execute_extension_command("menu:Fixture/Add Live").unwrap();
    let added = EditorDeclarationSnapshot::from_services(&services);
    assert!(
        added.menus.iter().any(|menu| menu.title == "Fixture/Live Item"
            && menu.command_id == "fixture.live.cmd"
            && menu.unavailable.is_none()),
        "runtime menu item should appear in host declarations: {:?}",
        added.menus
    );
    assert!(
        added
            .shortcuts
            .iter()
            .any(|shortcut| shortcut.command_id == "fixture.live.cmd"),
        "runtime shortcut should appear in host declarations"
    );
    assert!(
        added.windows.iter().any(|window| window.id == "fixture.live.window"),
        "runtime window should appear in host declarations"
    );
    assert!(
        added.overlays.iter().any(|overlay| overlay.viewport == VIEWPORT
            && overlay.id == "fixture.live.overlay"
            && overlay.document.as_deref() == Some("assets/editor/LiveOverlay.html")),
        "runtime overlay should appear in open viewport: {:?}",
        added.overlays
    );

    services.execute_extension_command("fixture.live.cmd").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "ran");

    services.execute_extension_command("menu:Fixture/Remove Live").unwrap();
    let removed = EditorDeclarationSnapshot::from_services(&services);
    assert!(!removed.menus.iter().any(|menu| menu.title == "Fixture/Live Item"));
    assert!(
        !removed
            .shortcuts
            .iter()
            .any(|shortcut| shortcut.command_id == "fixture.live.cmd")
    );
    assert!(!removed.windows.iter().any(|window| window.id == "fixture.live.window"));
    assert!(
        !removed
            .overlays
            .iter()
            .any(|overlay| overlay.id == "fixture.live.overlay")
    );
    assert!(services.execute_extension_command("fixture.live.cmd").is_err());

    services.shutdown_with_host();
}

const CLASHING_REGISTRATIONS_FIXTURE: &str = r#"
using System;
using Acacia.Editor;
using Acacia.Editor.Windows;

namespace AcaciaEditorHostFixture;

[EditorWindow("fixture.clash.window", DisplayName = "Before")]
public sealed class ClashStatusWindow : EditorWindow
{
    public static ClashStatusWindow? Current { get; private set; }

    public override void OnEnable() => Current = this;
}

public static class ClashingRegistrationsPlugin
{
    private static IDisposable? _handleX;
    private static IDisposable? _handleY;

    [MenuItem("Fixture/Register Clash")]
    private static void RegisterClash()
    {
        _handleX = EditorCommandRegistry.Register(
            new CommandDescriptor("pkg.clash.x", "Clashing X", "Fixture", ""),
            _ => { }
        );
        _handleY = EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.clash.y", "Live Y", "Fixture", ""),
            _ => System.IO.File.WriteAllText(Y_MARKER, "y-ran")
        );
    }

    [MenuItem("Fixture/Existing Command")]
    private static void ExistingCommand()
    {
        System.IO.File.WriteAllText(EXISTING_MARKER, "existing-ran");
        ClashStatusWindow.Current?.Repaint();
    }

    [MenuItem("Fixture/Dispose Clash")]
    private static void DisposeClash()
    {
        _handleX?.Dispose();
        _handleX = null;
    }
}
"#;

#[test]
fn clashing_runtime_registration_reports_once_keeps_last_good_and_recovers_on_dispose() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let existing_marker = fixture.path().join("existing.txt");
    let y_marker = fixture.path().join("y.txt");
    let source = CLASHING_REGISTRATIONS_FIXTURE
        .replace(
            "EXISTING_MARKER",
            &serde_json::to_string(existing_marker.to_str().unwrap()).unwrap(),
        )
        .replace("Y_MARKER", &serde_json::to_string(y_marker.to_str().unwrap()).unwrap());
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);

    let managed = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    let mut linked = ManagedEditorDeclarations::default();
    linked
        .commands
        .push(acacia_script_manifest::editor::CommandDeclaration {
            id: "pkg.clash.x".into(),
            display_name: "Package X".into(),
            category: "Package".into(),
            description: String::new(),
        });
    let mut composed = LoadedEditorDeclarations::from_provider(managed, ExtensionProvider::CoreClr);
    composed
        .append(
            LoadedEditorDeclarations::from_provider(linked, ExtensionProvider::Linked),
            "managed editor",
            "package editors",
        )
        .unwrap();

    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    services.install_extensions(composed).unwrap();
    services
        .dock()
        .borrow_mut()
        .open_or_select_panel("fixture.clash.window");
    services.sync_extension_windows();
    let repaints_before = services
        .extension_window_content("fixture.clash.window")
        .unwrap()
        .repaints;

    let clash_errors = || {
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| {
                entry.level == acacia_editor::state::ConsoleLevel::Error && entry.message.contains("pkg.clash.x")
            })
            .count()
    };

    services
        .execute_extension_command("menu:Fixture/Register Clash")
        .expect("a clashing runtime registration must not break command execution");
    assert_eq!(clash_errors(), 1, "clashing revision must be reported once");

    // A later refresh, an already declared command and an open window all keep working without repeating the error.
    services.refresh_managed_windows().unwrap();
    services
        .execute_extension_command("menu:Fixture/Existing Command")
        .expect("already declared command must still run");
    assert_eq!(std::fs::read_to_string(&existing_marker).unwrap(), "existing-ran");
    assert!(
        services
            .extension_window_content("fixture.clash.window")
            .unwrap()
            .repaints
            > repaints_before,
        "open window must keep refreshing while a clashing registration is held"
    );
    assert_eq!(
        clash_errors(),
        1,
        "failed revision counts as seen and must not repeat errors on later refreshes"
    );
    assert!(
        services.execute_extension_command("fixture.clash.y").is_err(),
        "rejected revision must keep last good declarations"
    );

    // Disposing the clashing handle advances to a clean revision, so `y` now applies.
    services
        .execute_extension_command("menu:Fixture/Dispose Clash")
        .expect("disposing the clashing handle must succeed");
    assert_eq!(clash_errors(), 1);
    services
        .execute_extension_command("fixture.clash.y")
        .expect("non-clashing runtime command y must be registered after clash is disposed");
    assert_eq!(std::fs::read_to_string(&y_marker).unwrap(), "y-ran");

    services.shutdown_with_host();
}
