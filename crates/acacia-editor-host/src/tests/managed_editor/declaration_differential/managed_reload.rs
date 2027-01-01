use super::*;

/// A command and a window registered from `[OnCodeInitializing]`, a static
/// `[MenuItem]` command the declaration table carries before any code runs,
/// and an `[OnCodeDeinitializing]` hook that records each generation that
/// stopped.
fn plugin_source(marker: &Path, generation: &str, with_removed: bool) -> String {
    let disabled = serde_json::to_string(marker.with_extension("disabled").to_str().unwrap()).unwrap();
    let marker = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    let removed = if with_removed {
        "EditorCommandRegistry.Register(new CommandDescriptor(\"fixture.reload.removed\", \"Remove Me\", \"Fixture\", \"\"), _ => { });"
    } else {
        ""
    };
    format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
public static class ReloadFixture {{
    [OnCodeInitializing]
    private static void Initialize() {{
        EditorCommandRegistry.Register(
            new CommandDescriptor("fixture.reload.keep", "{generation}", "Fixture", ""),
            _ => System.IO.File.WriteAllText({marker}, "{generation}"));
        EditorWindowRegistry.Register(
            new EditorWindowDescriptor("fixture.reload.window", "{generation}", "Fixture", DockArea.Right),
            () => new ReloadWindow());
        {removed}
    }}
    [OnCodeDeinitializing]
    private static void Deinitialize() {{
        System.IO.File.AppendAllText({disabled}, "{generation}\n");
    }}
    [MenuItem("Fixture/Reload")]
    private static void Menu() {{ }}
}}
public sealed class ReloadWindow : EditorWindow {{ }}
"#
    )
}

/// Native plugins change while no editor code is running, so old code never calls
/// a plugin that went away and new code never starts without its plugin.
#[test]
fn native_plugins_change_between_the_old_code_stopping_and_the_new_code_starting() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("order.txt");
    let literal = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    let source = |generation: &str| {
        let hook = |attribute: &str, name: &str, stage: &str| {
            format!(
                "[{attribute}] private static void {name}() => System.IO.File.AppendAllText({literal}, \"{generation} {stage}\\n\");\n"
            )
        };
        format!(
            "using Acacia.Editor;\npublic static class OrderFixture {{\n{}{}{}{}}}\n",
            hook("OnCodeLoaded", "Loaded", "loaded"),
            hook("OnCodeInitializing", "Initializing", "initializing"),
            hook("OnCodeDeinitializing", "Deinitializing", "deinitializing"),
            hook("OnCodeUnloading", "Unloading", "unloading"),
        )
    };
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source("old"));
    let producer = CoreClrDeclarationProducer;
    producer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();

    write(&fixture.path().join("FixturePlugin.cs"), &source("new"));
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    producer
        .reload_declarations(
            DeclarationLoadRequest {
                extra_plugin_assembly: Some(&assembly),
                ..Default::default()
            },
            &|_| Ok(()),
            &|| Ok(()),
            &|| {
                let order = std::fs::read_to_string(&marker).unwrap();
                std::fs::write(&marker, format!("{order}plugins replaced\n")).unwrap();
                Ok(Default::default())
            },
        )
        .unwrap();

    let order = std::fs::read_to_string(&marker).unwrap();
    assert_eq!(
        order.lines().collect::<Vec<_>>(),
        [
            "old loaded",
            "old initializing",
            "old deinitializing",
            "old unloading",
            "plugins replaced",
            "new loaded",
            "new initializing",
        ]
    );
    producer.startup_declarations(None, None, &[], &|_| Ok(())).unwrap();
}

#[test]
fn managed_same_path_rebuild_replaces_declarations_and_command_implementation() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("invocation.txt");
    let source = plugin_source(&marker, "Before rebuild", true);
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);
    let producer = CoreClrDeclarationProducer;
    let first = producer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    assert!(first.commands.iter().any(|entry| entry.id == "fixture.reload.removed"));
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            first,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services.execute_extension_command("fixture.reload.keep").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "Before rebuild");

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &plugin_source(&marker, "After rebuild", false),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    let next = producer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    assert!(!next.commands.iter().any(|entry| entry.id == "fixture.reload.removed"));
    assert_eq!(
        next.windows
            .iter()
            .find(|entry| entry.id == "fixture.reload.window")
            .unwrap()
            .title,
        "After rebuild"
    );
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            next,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services.execute_extension_command("fixture.reload.keep").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "After rebuild");

    // The candidate is checked against the Rust declarations before any of
    // its code runs; a conflict in what its table declares keeps the running
    // generation.
    write(
        &fixture.path().join("FixturePlugin.cs"),
        &plugin_source(&marker, "Conflicting candidate", false),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    let error = producer
        .startup_declarations(Some(&assembly), None, &[], &|candidate| {
            let mut composed = candidate.clone();
            let mut rust = ManagedEditorDeclarations::default();
            rust.commands.push(
                candidate
                    .commands
                    .iter()
                    .find(|command| command.id == "menu:Fixture/Reload")
                    .unwrap()
                    .clone(),
            );
            composed.append(rust, "managed editor", "Rust editor")?;
            Ok(())
        })
        .unwrap_err();
    assert!(
        matches!(
            &error,
            crate::managed_editor::ManagedEditorLoadError::Declaration(
                acacia_script_manifest::editor::DeclarationError::DuplicateIdentity {
                    kind: "command",
                    id,
                    first_producer,
                    second_producer,
                }
            ) if id == "menu:Fixture/Reload"
                && first_producer == "managed editor"
                && second_producer == "Rust editor"
        ),
        "{error}"
    );
    std::fs::remove_file(&marker).unwrap();
    services.execute_extension_command("fixture.reload.keep").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "After rebuild");

    // A value the window registry refuses fails that registration inside the
    // hook. The reload itself goes ahead without the window.
    write(
        &fixture.path().join("FixturePlugin.cs"),
        &plugin_source(&marker, "Invalid declaration", false).replace("DockArea.Right", "(DockArea)999"),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    let invalid = producer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    assert!(!invalid.windows.iter().any(|entry| entry.id == "fixture.reload.window"));
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            invalid,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services.execute_extension_command("fixture.reload.keep").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "Invalid declaration");

    let without_plugin = producer.startup_declarations(None, None, &[], &|_| Ok(())).unwrap();
    assert!(
        !without_plugin
            .commands
            .iter()
            .any(|entry| entry.id.starts_with("fixture.reload."))
    );
    assert!(
        !without_plugin
            .windows
            .iter()
            .any(|entry| entry.id == "fixture.reload.window")
    );
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            without_plugin,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    assert!(matches!(
        services.execute_extension_command("fixture.reload.keep"),
        Err(crate::editor_services::ExtensionServiceError::CommandNotRegistered { .. })
    ));
    // Only generations that started stop; the rejected candidate never ran.
    assert_eq!(
        std::fs::read_to_string(marker.with_extension("disabled")).unwrap(),
        "Before rebuild\nAfter rebuild\nInvalid declaration\n",
    );
}

#[test]
fn rejected_managed_rebuild_preserves_uninvoked_private_dependency() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let helper = tempfile::tempdir().unwrap();
    let helper_project = helper.path().join("Helper.csproj");
    write(
        &helper_project,
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup></Project>",
    );
    let helper_source = helper.path().join("Helper.cs");
    write(
        &helper_source,
        "public static class Helper { public static string Value() => \"original helper\"; }",
    );
    let marker = fixture.path().join("invocation.txt");
    let project = fixture.path().join("fixture.csproj");
    write(
        &project,
        &fixture_project(&dotnet).replace(
            "</Project>",
            &format!(
                "<ItemGroup><ProjectReference Include=\"{}\" /></ItemGroup></Project>",
                helper_project.display()
            ),
        ),
    );
    let plugin = fixture.path().join("FixturePlugin.cs");
    let source = plugin_source(&marker, "Private dependency", false)
        .replace(", \"Private dependency\"));", ", Helper.Value()));");
    write(&plugin, &source);
    dotnet_build(&project, fixture.path(), &[]);
    let assembly = fixture.path().join(format!("bin/Debug/net10.0/{FIXTURE_ASSEMBLY}.dll"));
    let producer = CoreClrDeclarationProducer;
    producer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    assert!(!marker.exists());

    write(
        &helper_source,
        "public static class Helper { public static string Value() => \"rebuilt helper\"; }",
    );
    write(&plugin, &plugin_source(&marker, "Rejected dependency", false));
    dotnet_build(&project, fixture.path(), &[]);
    assert!(
        producer
            .startup_declarations(Some(&assembly), None, &[], &|_| {
                Err(ManagedEditorLoadError::Project("rejected".into()))
            })
            .is_err()
    );
    execute_command("fixture.reload.keep").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "original helper");
    producer.startup_declarations(None, None, &[], &|_| Ok(())).unwrap();
}
