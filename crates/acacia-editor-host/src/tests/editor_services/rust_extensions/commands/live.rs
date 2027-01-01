use super::*;

#[test]
fn csharp_editor_commands_use_live_host_across_providers_without_looping() {
    use crate::managed_editor::tests::declaration_differential::{MANAGED_TEST_LOCK, managed_editor_dir};
    use crate::test_support::managed_editor::build_fixture_assembly;
    use acacia_editor_protocol::{EditorHostRequest, routes::api};

    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let _ = crate::managed_editor::shutdown_startup_session();

    let fixture = Fixture::new(&["commands"]);
    let build = tempfile::tempdir().unwrap();
    let marker = fixture.project.path().join("cs-live-commands.txt");
    let marker_json = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    let source = format!(
        r#"
using System;
using System.Collections.Generic;
using System.Linq;
using Acacia.Editor;
using Acacia.Editor.Windows;

public static class LiveCommandsFromCSharpFixture
{{
    private static void Log(string line) =>
        System.IO.File.AppendAllText({marker_json}, line + "\n");

    [OnCodeInitializing]
    private static void Init()
    {{
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.cs.nested-target", "Nested Target", "Fixture", "Nested C# target"),
            ctx => Log("nested:" + (ctx.Arguments.TryGetValue("tag", out var value) ? value : "none")));
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.cs.throws-invalid", "Throws Invalid", "Fixture", "Throws"),
            _ => throw new InvalidOperationException("inner boom"));
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.cs.throws-state", "Throws State", "Fixture", "Throws state"),
            _ => throw new EditorHostException(EditorHostErrorKind.State, "custom state refusal"));
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.cs.probe", "Probe Host Commands", "Fixture", "Calls EditorCommands"),
            _ =>
            {{
                var all = EditorCommandRegistry.GetAll();
                Log("has-rust-cmd=" + all.Any(c => c.Id == "menu:Fixture/Rust Command"));
                Log("has-cs-cmd=" + all.Any(c => c.Id == "fixture.cs.probe"));

                var found = EditorCommandRegistry.Search("rust command");
                Log("search=" + string.Join(",", found.Select(c => c.Id)));

                var menus = EditorCommandRegistry.GetAllMenuItems();
                Log("has-rust-menu=" + menus.Any(m => m.Path == "Fixture/Rust Command"));

                var shortcuts = EditorCommandRegistry.GetAllShortcuts();
                Log("has-rust-shortcut=" + shortcuts.Any(s => s.CommandId == "fixture.rust.shortcut"));

                EditorCommandRegistry.Execute("menu:Fixture/Rust Command");
                EditorCommandRegistry.Execute(
                    new CommandContext(
                        "fixture.cs.nested-target",
                        new Dictionary<string, string> {{ ["tag"] = "from-cs" }}
                    )
                );

                try
                {{
                    EditorCommandRegistry.Execute("fixture.unknown.missing");
                    Log("unknown=unexpected-success");
                }}
                catch (EditorBridgeUnavailableException ex)
                {{
                    Log("unknown=MissingRoute:" + ex.Message.Contains("fixture.unknown.missing"));
                }}

                try
                {{
                    EditorCommandRegistry.Execute("fixture.cs.throws-invalid");
                    Log("throws-invalid=unexpected-success");
                }}
                catch (EditorHostException ex)
                {{
                    Log("throws-invalid=" + ex.Kind + ":" + ex.Message.Contains("inner boom"));
                }}

                try
                {{
                    EditorCommandRegistry.Execute("fixture.cs.throws-state");
                    Log("throws-state=unexpected-success");
                }}
                catch (EditorHostException ex)
                {{
                    Log("throws-state=" + ex.Kind + ":" + ex.Message.Contains("custom state refusal"));
                }}
            }});
    }}
}}
"#
    );
    let assembly = build_fixture_assembly(&dotnet, build.path(), &source);
    let services = fixture.services();
    let linked = fixture.linked(&services);
    services
        .reload_extensions_with(
            Some(&assembly),
            &crate::managed_editor::CoreClrDeclarationProducer,
            &|| Ok(linked.clone()),
        )
        .unwrap();

    {
        let _host = services.extension_scope();
        let response = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "fixture.cs.probe".into()),
        );
        assert!(response.is_success(), "{response:?}");
    }

    let lines: Vec<String> = std::fs::read_to_string(&marker)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        lines,
        [
            "has-rust-cmd=True",
            "has-cs-cmd=True",
            "search=menu:Fixture/Rust Command",
            "has-rust-menu=True",
            "has-rust-shortcut=True",
            "nested:from-cs",
            "unknown=MissingRoute:True",
            "throws-invalid=HostFailure:True",
            "throws-state=State:True",
        ],
        "C# EditorCommandRegistry.* must see and execute commands across all providers via the host"
    );
    assert_eq!(&fixture.calls()[2..], ["first:menu"]);
    services.shutdown_with_host();
}

#[test]
fn commands_execute_checks_validators_against_present_state_without_tick() {
    use crate::managed_editor::tests::declaration_differential::{MANAGED_TEST_LOCK, managed_editor_dir};
    use crate::test_support::managed_editor::build_fixture_assembly;
    use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostValue, routes::api};

    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let _ = crate::managed_editor::shutdown_startup_session();

    let fixture = Fixture::new(&["commands"]);
    let build = tempfile::tempdir().unwrap();
    let marker = fixture.project.path().join("cs-validators.txt");
    let marker_json = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    let source = format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Editor.World;

public static class LiveValidatorFixture
{{
    [MenuItem("Fixture/C# Selection")]
    private static void RunSelection() =>
        System.IO.File.AppendAllText({marker_json}, "cs:selectionCommand\n");

    [MenuItem("Fixture/C# Selection", Validate = true)]
    private static bool ValidateSelection() => Selection.Nodes.Count > 0;
}}
"#
    );
    let assembly = build_fixture_assembly(&dotnet, build.path(), &source);
    let services = fixture.services();
    let linked = fixture.linked(&services);
    services
        .reload_extensions_with(
            Some(&assembly),
            &crate::managed_editor::CoreClrDeclarationProducer,
            &|| Ok(linked.clone()),
        )
        .unwrap();

    // Create a node, clear selection, and deliver events so the cached menu state says both commands are disabled.
    assert!(services.session().borrow_mut().create_node().is_success());
    let node_id = services.session().borrow().selected_node_ids()[0].clone();
    {
        let _host = services.extension_scope();
        let cleared = dispatch_commands_route(&services, &EditorHostRequest::new(api::EDITOR_SESSION_SELECTION_CLEAR));
        assert!(cleared.is_success(), "{cleared:?}");
        services.deliver_editor_events();
        assert!(!services.extension_command_enabled("menu:Fixture/C# Selection"));
        assert!(!services.extension_command_enabled("menu:Fixture/Rust Selection"));

        // Select the node with NO tick and NO deliver_editor_events() before executing either command.
        let selected = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_SESSION_SELECTION_SET)
                .with_argument("node", EditorHostValue::String(node_id)),
        );
        assert!(selected.is_success(), "{selected:?}");

        let run_cs = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "menu:Fixture/C# Selection".into()),
        );
        assert!(
            run_cs.is_success(),
            "C# selection-gated command must succeed immediately after selecting a node without a tick: {run_cs:?}"
        );

        let run_rust = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "menu:Fixture/Rust Selection".into()),
        );
        assert!(
            run_rust.is_success(),
            "Linked Rust selection-gated command must succeed immediately after selecting a node without a tick: \
             {run_rust:?}"
        );

        // Now deliver events while selected so the cached menu state says both commands are enabled.
        services.deliver_editor_events();
        assert!(services.extension_command_enabled("menu:Fixture/C# Selection"));
        assert!(services.extension_command_enabled("menu:Fixture/Rust Selection"));

        // Clear selection with NO tick and NO deliver_editor_events() before executing either command.
        let cleared_again =
            dispatch_commands_route(&services, &EditorHostRequest::new(api::EDITOR_SESSION_SELECTION_CLEAR));
        assert!(cleared_again.is_success(), "{cleared_again:?}");

        let refused_cs = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "menu:Fixture/C# Selection".into()),
        );
        assert_eq!(
            refused_cs.error.as_ref().map(|e| e.kind),
            Some(EditorHostErrorKind::State),
            "C# selection-gated command must be refused immediately after clearing selection without a tick: \
             {refused_cs:?}"
        );

        let refused_rust = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "menu:Fixture/Rust Selection".into()),
        );
        assert_eq!(
            refused_rust.error.as_ref().map(|e| e.kind),
            Some(EditorHostErrorKind::State),
            "Linked Rust selection-gated command must be refused immediately after clearing selection without a tick: \
             {refused_rust:?}"
        );
    }

    let cs_lines: Vec<String> = std::fs::read_to_string(&marker)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(cs_lines, ["cs:selectionCommand"]);
    assert!(
        fixture
            .calls()
            .iter()
            .filter(|line| line.as_str() == "first:selectionCommand")
            .count()
            == 1,
        "{:?}",
        fixture.calls()
    );
    services.shutdown_with_host();
}
