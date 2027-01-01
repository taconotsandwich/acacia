use super::*;

#[path = "commands/live.rs"]
mod live;

#[test]
fn package_editor_menus_shortcuts_and_validators_use_the_live_command_path() {
    crate::initialize_editor_registry();
    let fixture = Fixture::new(&["commands"]);
    let services = fixture.services();
    fixture.install(&services);
    {
        let _host = services.extension_scope();
        services.deliver_editor_events();
    }
    let selected = "menu:Fixture/Rust Selection";
    assert!(!services.extension_command_enabled(selected));
    assert!(matches!(
        services.execute_extension_command(selected),
        Err(crate::editor_services::ExtensionServiceError::CommandDisabled { .. })
    ));
    let snapshot = crate::managed_editor::presentation::EditorDeclarationSnapshot::from_services(&services);
    let menu = snapshot
        .menus
        .iter()
        .find(|menu| menu.command_id == "menu:Fixture/Rust Command")
        .unwrap();
    assert!(menu.unavailable.is_none());
    services.execute_extension_command(&menu.command_id).unwrap();
    let shortcut = snapshot
        .shortcuts
        .iter()
        .find(|shortcut| shortcut.command_id == "fixture.rust.shortcut")
        .unwrap();
    services.execute_extension_command(&shortcut.command_id).unwrap();
    services.execute_extension_command("menu:Fixture/Rust Relay").unwrap();
    {
        let _host = services.extension_scope();
        assert!(services.session().borrow_mut().create_node().is_success());
        services.deliver_editor_events();
    }
    assert!(services.extension_command_enabled(selected));
    services.execute_extension_command(selected).unwrap();
    assert_eq!(
        &fixture.calls()[2..],
        [
            "first:menu",
            "first:shortcut",
            "first:shortcut",
            "first:selection",
            "first:selectionCommand"
        ]
    );
    assert!(!services.extension_command_enabled("menu:Fixture/Broken"));
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("broken Rust validator"))
    );
    services.shutdown_with_host();
    assert!(services.execute_extension_command("menu:Fixture/Rust Command").is_err());
}

/// Package editors whose validators answer the state they hold, or whose
/// validators cannot be read when they hold none.
struct LinkedValidators(Option<serde_json::Value>);

impl acacia_editor_rs::LinkedEditors for LinkedValidators {
    fn plugins(&self) -> std::collections::BTreeSet<&'static str> {
        Default::default()
    }

    fn declarations(
        &self,
        _: &std::collections::BTreeSet<String>,
    ) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        unreachable!("only the validators are read")
    }

    fn initialize(
        &self,
        _: &std::collections::BTreeSet<String>,
        _: Option<&std::path::Path>,
        _: &serde_json::Value,
        _: acacia_editor_rs::CodeLoadReason,
        _: Box<
            dyn Fn(
                acacia_editor_rs::native::HostRequest,
            ) -> Result<serde_json::Value, acacia_editor_protocol::EditorHostError>,
        >,
    ) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        unreachable!("only the validators are read")
    }

    fn is_running(&self) -> bool {
        true
    }

    fn call(
        &self,
        operation: &str,
        _: &serde_json::Value,
    ) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        assert_eq!(operation, "disabledCommands");
        self.0.clone().ok_or(acacia_editor_rs::LinkedEditorError::NotRunning)
    }

    fn package_asset(
        &self,
        _: &std::collections::BTreeSet<String>,
        _: &str,
    ) -> Result<&'static [u8], acacia_editor_rs::PackageAssetError> {
        unreachable!("only the validators are read")
    }

    fn shutdown(&self, _: acacia_editor_rs::CodeUnloadReason) -> serde_json::Value {
        serde_json::Value::Null
    }
}

fn declared(provider: ExtensionProvider, ids: &[&str]) -> crate::managed_editor::LoadedEditorDeclarations {
    let commands = ids
        .iter()
        .map(|id| acacia_script_manifest::editor::CommandDeclaration {
            id: (*id).into(),
            display_name: (*id).into(),
            category: "Tests".into(),
            description: String::new(),
        })
        .collect();
    crate::managed_editor::LoadedEditorDeclarations::from_provider(
        crate::managed_editor::ManagedEditorDeclarations {
            commands,
            ..Default::default()
        },
        provider,
    )
}

#[test]
fn a_provider_whose_validators_cannot_be_read_disables_only_its_own_commands() {
    crate::initialize_editor_registry();
    let session = Rc::new(RefCell::new(acacia_editor::session::EditorSession::new()));
    let mut declarations = declared(ExtensionProvider::CoreClr, &["menu:Managed/Run"]);
    declarations
        .append(
            declared(ExtensionProvider::Linked, &["menu:Linked/On", "menu:Linked/Off"]),
            "managed",
            "linked",
        )
        .unwrap();
    let code = |managed_fails: bool, linked: Option<serde_json::Value>| {
        let managed = crate::test_support::editor_events::Recorder::with_failures(&session, managed_fails);
        managed.disable(&["menu:Managed/Run"]);
        super::super::ExtensionEditorCode {
            managed: Some(Rc::new(managed)),
            rust: vec![RustEditor::linked(Rc::new(LinkedValidators(linked)))],
            invocations: declarations.invocations.clone(),
            native: Default::default(),
            session: Rc::downgrade(&session),
        }
    };
    let entries = || session.borrow().snapshot().console_entries;
    let linked_answer = serde_json::json!({"disabled": ["menu:Linked/Off"], "failures": []});

    let before = entries().len();
    let disabled = code(true, Some(linked_answer)).disabled_commands().unwrap();
    assert_eq!(disabled, ["menu:Managed/Run", "menu:Linked/Off"]);
    let added: Vec<_> = entries()[before..]
        .iter()
        .map(|entry| (entry.level, entry.message.clone(), entry.source.clone()))
        .collect();
    assert_eq!(
        added,
        [(
            acacia_editor::state::ConsoleLevel::Error,
            "Editor menu validators could not be read, so their commands are disabled: a validator threw".to_owned(),
            "editor extensions".to_owned(),
        )]
    );

    let before = entries().len();
    let disabled = code(false, None).disabled_commands().unwrap();
    assert_eq!(disabled, ["menu:Managed/Run", "menu:Linked/Off", "menu:Linked/On"]);
    let added: Vec<_> = entries()[before..]
        .iter()
        .map(|entry| (entry.level, entry.message.clone(), entry.source.clone()))
        .collect();
    assert_eq!(
        added,
        [(
            acacia_editor::state::ConsoleLevel::Error,
            "Editor menu validators could not be read, so their commands are disabled: No linked Rust editor \
             session is running"
                .to_owned(),
            "Rust editor extensions".to_owned(),
        )]
    );
}

fn dispatch_commands_route(
    services: &EditorServices,
    request: &acacia_editor_protocol::EditorHostRequest,
) -> acacia_editor_protocol::EditorHostResponse {
    let metrics = crate::render_coordinator::tick::EditorSurfaceMetrics {
        world: None,
        asset_preview: None,
        game_view: None,
    };
    crate::live_routes::dispatch_request(
        &acacia_editor::host::EditorHost::new(),
        services,
        metrics,
        request,
        crate::live_routes::RouteCaller::Code,
    )
    .response
}

#[test]
fn commands_routes_serve_linked_rust_editors_without_csharp_loaded() {
    use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostValue, routes::api};

    crate::initialize_editor_registry();
    let fixture = Fixture::new(&["commands"]);
    let services = fixture.services();
    fixture.install(&services);
    {
        let _host = services.extension_scope();
        services.deliver_editor_events();
    }

    for route in [
        api::EDITOR_WINDOW_COMMANDS_EXECUTE,
        api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS,
        api::EDITOR_WINDOW_COMMANDS_SEARCH,
        api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS,
        api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS,
    ] {
        let spec = acacia_editor_protocol::routes::route_spec(route).unwrap();
        assert!(
            crate::live_routes::serves(&services, spec),
            "{route} must be served even when no C# editor code is loaded"
        );
    }

    // 1. GetRegisteredCommands returns linked commands sorted by (category, displayName, id).
    let commands_resp = dispatch_commands_route(
        &services,
        &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS),
    );
    assert!(commands_resp.is_success(), "{commands_resp:?}");
    let commands = serde_json::to_value(commands_resp.value.unwrap()).unwrap();
    let command_list = commands.as_array().unwrap();
    assert!(
        command_list
            .iter()
            .any(|entry| entry["id"] == "menu:Fixture/Rust Command"),
        "{commands}"
    );
    assert!(
        command_list.iter().any(|entry| entry["id"] == "fixture.rust.shortcut"),
        "{commands}"
    );
    let command_keys: Vec<_> = command_list
        .iter()
        .map(|entry| {
            (
                entry["category"].as_str().unwrap(),
                entry["displayName"].as_str().unwrap(),
                entry["id"].as_str().unwrap(),
            )
        })
        .collect();
    let mut sorted_command_keys = command_keys.clone();
    sorted_command_keys.sort();
    assert_eq!(command_keys, sorted_command_keys);

    // 2. Search matches case-insensitively and empty/whitespace query returns all commands.
    let search_resp = dispatch_commands_route(
        &services,
        &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_SEARCH).with_argument("query", "rust command".into()),
    );
    assert!(search_resp.is_success(), "{search_resp:?}");
    let found = serde_json::to_value(search_resp.value.unwrap()).unwrap();
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
    assert_eq!(found[0]["id"], "menu:Fixture/Rust Command");

    let empty_search = dispatch_commands_route(
        &services,
        &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_SEARCH).with_argument("query", "   ".into()),
    );
    assert!(empty_search.is_success(), "{empty_search:?}");
    assert_eq!(
        serde_json::to_value(empty_search.value.unwrap()).unwrap(),
        commands,
        "whitespace query must return all registered commands"
    );

    // 3. GetRegisteredMenuItems returns linked menu items sorted by (order, path).
    let menus_resp = dispatch_commands_route(
        &services,
        &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS),
    );
    assert!(menus_resp.is_success(), "{menus_resp:?}");
    let menus = serde_json::to_value(menus_resp.value.unwrap()).unwrap();
    let menu_list = menus.as_array().unwrap();
    assert!(
        menu_list
            .iter()
            .any(|entry| entry["path"] == "Fixture/Rust Command" && entry["commandId"] == "menu:Fixture/Rust Command"),
        "{menus}"
    );
    let menu_keys: Vec<_> = menu_list
        .iter()
        .map(|entry| (entry["order"].as_i64().unwrap(), entry["path"].as_str().unwrap()))
        .collect();
    let mut sorted_menu_keys = menu_keys.clone();
    sorted_menu_keys.sort();
    assert_eq!(menu_keys, sorted_menu_keys);

    // 4. GetRegisteredShortcuts returns linked shortcuts sorted by (commandId, context).
    let shortcuts_resp = dispatch_commands_route(
        &services,
        &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS),
    );
    assert!(shortcuts_resp.is_success(), "{shortcuts_resp:?}");
    let shortcuts = serde_json::to_value(shortcuts_resp.value.unwrap()).unwrap();
    let shortcut_list = shortcuts.as_array().unwrap();
    assert!(
        shortcut_list
            .iter()
            .any(|entry| entry["commandId"] == "menu:Fixture/Rust Command" && entry["shortcut"] == "Ctrl+Alt+R"),
        "{shortcuts}"
    );
    assert!(
        shortcut_list
            .iter()
            .any(|entry| entry["commandId"] == "fixture.rust.shortcut" && entry["shortcut"] == "Ctrl+Alt+N"),
        "{shortcuts}"
    );
    let shortcut_keys: Vec<_> = shortcut_list
        .iter()
        .map(|entry| (entry["commandId"].as_str().unwrap(), entry["context"].as_str()))
        .collect();
    let mut sorted_shortcut_keys = shortcut_keys.clone();
    sorted_shortcut_keys.sort();
    assert_eq!(shortcut_keys, sorted_shortcut_keys);

    // 5. Execute runs linked commands by commandId and by context, respects validators,
    //    and reports MissingRoute / InvalidArguments cleanly.
    {
        let _host = services.extension_scope();
        let exec_menu = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "menu:Fixture/Rust Command".into()),
        );
        assert!(exec_menu.is_success(), "{exec_menu:?}");

        let exec_ctx = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE).with_argument(
                "context",
                EditorHostValue::from_json(serde_json::json!({
                    "commandId": "fixture.rust.shortcut",
                    "arguments": {},
                })),
            ),
        );
        assert!(exec_ctx.is_success(), "{exec_ctx:?}");

        let disabled = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "menu:Fixture/Rust Selection".into()),
        );
        assert_eq!(
            disabled.error.as_ref().map(|e| e.kind),
            Some(EditorHostErrorKind::State),
            "{disabled:?}"
        );

        let missing = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "missing.command".into()),
        );
        assert_eq!(
            missing.error.as_ref().map(|e| e.kind),
            Some(EditorHostErrorKind::MissingRoute),
            "{missing:?}"
        );

        for invalid in [
            EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE),
            EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE).with_argument(
                "context",
                EditorHostValue::from_json(serde_json::json!({ "arguments": { "k": "v" } })),
            ),
            EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE).with_argument(
                "context",
                EditorHostValue::from_json(serde_json::json!({
                    "commandId": "fixture.rust.shortcut",
                    "arguments": { "k": 1 },
                })),
            ),
            EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE).with_argument(
                "context",
                EditorHostValue::from_json(serde_json::json!({
                    "commandId": "fixture.rust.shortcut",
                    "arguments": "bad",
                })),
            ),
        ] {
            let response = dispatch_commands_route(&services, &invalid);
            assert_eq!(
                response.error.as_ref().map(|e| e.kind),
                Some(EditorHostErrorKind::InvalidArguments),
                "{invalid:?} -> {response:?}"
            );
        }
    }
    assert_eq!(&fixture.calls()[2..], ["first:menu", "first:shortcut"]);

    // Headless editors still refuse Window-scope Commands.* routes.
    let headless = EditorServices::headless(acacia_editor::session::EditorSession::new()).unwrap();
    let refused = dispatch_commands_route(
        &headless,
        &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS),
    );
    assert_eq!(
        refused.error.as_ref().map(|e| e.kind),
        Some(EditorHostErrorKind::State),
        "{refused:?}"
    );
    services.shutdown_with_host();
}

#[test]
fn commands_routes_merge_and_execute_across_csharp_and_linked_rust_providers() {
    use crate::managed_editor::tests::declaration_differential::{MANAGED_TEST_LOCK, managed_editor_dir};
    use crate::test_support::managed_editor::build_fixture_assembly;
    use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostValue, routes::api};

    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let _ = crate::managed_editor::shutdown_startup_session();

    let fixture = Fixture::new(&["commands"]);
    let build = tempfile::tempdir().unwrap();
    let marker = fixture.project.path().join("cs-commands.txt");
    let marker_json = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    let source = format!(
        r#"
using System;
using Acacia.Editor;
using Acacia.Editor.Windows;

public static class CombinedCommandsFixture
{{
    private static IDisposable? _runtimeHandle;

    private static void Log(string line) =>
        System.IO.File.AppendAllText({marker_json}, line + "\n");

    [OnCodeInitializing]
    private static void Init()
    {{
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.cs.command", "C# Fixture Command", "Fixture", "Runs in C#"),
            ctx =>
            {{
                var mode = ctx.Arguments.TryGetValue("mode", out var value) ? value : "plain";
                Log("cs:" + mode);
            }});
        EditorCommandRegistry.RegisterMenuItem(new MenuItemDescriptor("Fixture/C# Command", "fixture.cs.command", -5));
        EditorCommandRegistry.RegisterShortcut(new ShortcutBinding("fixture.cs.command", "Ctrl+Alt+C"));
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.cs.add-runtime", "Add Runtime", "Fixture", "Adds a runtime command"),
            _ =>
            {{
                _runtimeHandle = EditorCommandRegistry.Register(
                    new CommandDescriptor("fixture.cs.runtime", "Runtime C# Command", "Fixture", "Added later"),
                    _ => Log("cs:runtime"));
            }});
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.cs.remove-runtime", "Remove Runtime", "Fixture", "Disposes runtime command"),
            _ =>
            {{
                _runtimeHandle?.Dispose();
                _runtimeHandle = null;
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

    // Queries return merged C# + Linked Rust declarations.
    let commands_resp = dispatch_commands_route(
        &services,
        &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS),
    );
    assert!(commands_resp.is_success(), "{commands_resp:?}");
    let commands = serde_json::to_value(commands_resp.value.unwrap()).unwrap();
    let list = commands.as_array().unwrap();
    assert!(
        list.iter().any(|entry| entry["id"] == "fixture.cs.command"),
        "{commands}"
    );
    assert!(
        list.iter().any(|entry| entry["id"] == "menu:Fixture/Rust Command"),
        "{commands}"
    );

    let search_resp = dispatch_commands_route(
        &services,
        &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_SEARCH).with_argument("query", "Fixture".into()),
    );
    let searched = serde_json::to_value(search_resp.value.unwrap()).unwrap();
    let searched_list = searched.as_array().unwrap();
    assert!(searched_list.iter().any(|entry| entry["id"] == "fixture.cs.command"));
    assert!(
        searched_list
            .iter()
            .any(|entry| entry["id"] == "menu:Fixture/Rust Command")
    );

    let menus = serde_json::to_value(
        dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS),
        )
        .value
        .unwrap(),
    )
    .unwrap();
    let menu_list = menus.as_array().unwrap();
    let cs_pos = menu_list
        .iter()
        .position(|entry| entry["path"] == "Fixture/C# Command")
        .unwrap();
    let rust_pos = menu_list
        .iter()
        .position(|entry| entry["path"] == "Fixture/Rust Command")
        .unwrap();
    assert!(
        cs_pos < rust_pos,
        "order -5 menu item must sort before order 0: {menus}"
    );

    let shortcuts = serde_json::to_value(
        dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS),
        )
        .value
        .unwrap(),
    )
    .unwrap();
    let shortcut_list = shortcuts.as_array().unwrap();
    assert!(
        shortcut_list
            .iter()
            .any(|entry| entry["commandId"] == "fixture.cs.command" && entry["shortcut"] == "Ctrl+Alt+C")
    );
    assert!(
        shortcut_list
            .iter()
            .any(|entry| entry["commandId"] == "fixture.rust.shortcut" && entry["shortcut"] == "Ctrl+Alt+N")
    );

    // Execute both providers (passing CommandContext arguments to C#) plus a runtime-registered C# command.
    {
        let _host = services.extension_scope();
        let cs_exec = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE).with_argument(
                "context",
                EditorHostValue::from_json(serde_json::json!({
                    "commandId": "fixture.cs.command",
                    "arguments": { "mode": "with-args" },
                })),
            ),
        );
        assert!(cs_exec.is_success(), "{cs_exec:?}");

        let rust_exec = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "menu:Fixture/Rust Command".into()),
        );
        assert!(rust_exec.is_success(), "{rust_exec:?}");

        let refreshes_before = services.managed_window_refreshes();
        let add_runtime = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "fixture.cs.add-runtime".into()),
        );
        assert!(add_runtime.is_success(), "{add_runtime:?}");

        let after_add = serde_json::to_value(
            dispatch_commands_route(
                &services,
                &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS),
            )
            .value
            .unwrap(),
        )
        .unwrap();
        assert!(
            after_add
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == "fixture.cs.runtime"),
            "runtime-registered C# command must appear on the very next request without refresh_managed_windows: \
             {after_add}"
        );
        let run_runtime = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "fixture.cs.runtime".into()),
        );
        assert!(
            run_runtime.is_success(),
            "runtime-registered C# command must execute on the very next request without refresh_managed_windows: \
             {run_runtime:?}"
        );

        let remove_runtime = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "fixture.cs.remove-runtime".into()),
        );
        assert!(remove_runtime.is_success(), "{remove_runtime:?}");

        let after_remove = serde_json::to_value(
            dispatch_commands_route(
                &services,
                &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS),
            )
            .value
            .unwrap(),
        )
        .unwrap();
        assert!(
            !after_remove
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == "fixture.cs.runtime"),
            "disposed runtime C# command must disappear on the very next request without refresh_managed_windows: \
             {after_remove}"
        );
        let run_disposed = dispatch_commands_route(
            &services,
            &EditorHostRequest::new(api::EDITOR_WINDOW_COMMANDS_EXECUTE)
                .with_argument("commandId", "fixture.cs.runtime".into()),
        );
        assert_eq!(
            run_disposed.error.as_ref().map(|e| e.kind),
            Some(EditorHostErrorKind::MissingRoute),
            "disposed runtime C# command must return MissingRoute on the very next request: {run_disposed:?}"
        );
        assert_eq!(
            services.managed_window_refreshes(),
            refreshes_before,
            "live command declaration sync must not trigger full managed window refreshes"
        );
    }

    let cs_lines: Vec<String> = std::fs::read_to_string(&marker)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(cs_lines, ["cs:with-args", "cs:runtime"]);
    assert_eq!(&fixture.calls()[2..], ["first:menu"]);
    services.shutdown_with_host();
}
