use super::*;

fn plugin_source(marker: &Path, generation: &str, with_removed: bool, fail: bool) -> String {
    let disabled =
        serde_json::to_string(marker.with_extension("disabled").to_str().unwrap()).unwrap();
    let marker = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    let removed = if with_removed {
        "editor.Commands.Register(new CommandDescriptor(\"fixture.reload.removed\", \"Remove Me\", \"Fixture\", \"\"), _ => { });"
    } else {
        ""
    };
    let failure = if fail {
        "throw new System.InvalidOperationException(\"fixture load failed\");"
    } else {
        ""
    };
    format!(
        r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
public sealed class ReloadFixture : EditorPlugin {{
    public override void OnEnable(EditorPluginContext editor) {{
        editor.Commands.Register(
            new CommandDescriptor("fixture.reload.keep", "{generation}", "Fixture", ""),
            _ => System.IO.File.WriteAllText({marker}, "{generation}"));
        editor.Windows.Register(
            new EditorWindowDescriptor("fixture.reload.window", "{generation}", "Fixture", DockArea.Right),
            () => new ReloadWindow());
        {removed}
        {failure}
    }}
    public override void OnDisable(EditorPluginContext editor) {{
        System.IO.File.AppendAllText({disabled}, "{generation}\n");
    }}
}}
public sealed class ReloadWindow : EditorWindow {{ }}
"#
    )
}

#[test]
fn managed_same_path_rebuild_replaces_declarations_and_command_implementation() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet = managed_editor_dir();
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("invocation.txt");
    let source = plugin_source(&marker, "Before rebuild", true, false);
    let assembly = build_fixture_assembly(&dotnet, fixture.path(), &source);
    let producer = CoreClrDeclarationProducer;
    let first = producer
        .startup_declarations(Some(&assembly), &|_| Ok(()))
        .unwrap();
    assert!(first
        .commands
        .iter()
        .any(|entry| entry.id == "fixture.reload.removed"));
    let services =
        crate::startup::tests::services_for_session(acacia_editor::session::EditorSession::new());
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            first,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    services
        .execute_extension_command("fixture.reload.keep")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "Before rebuild");

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &plugin_source(&marker, "After rebuild", false, false),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    let next = producer
        .startup_declarations(Some(&assembly), &|_| Ok(()))
        .unwrap();
    assert!(!next
        .commands
        .iter()
        .any(|entry| entry.id == "fixture.reload.removed"));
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
    services
        .execute_extension_command("fixture.reload.keep")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "After rebuild");

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &plugin_source(&marker, "Conflicting candidate", false, false),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    let error = producer
        .startup_declarations(Some(&assembly), &|candidate| {
            let mut composed = candidate.clone();
            let mut rust = ManagedEditorDeclarations::default();
            rust.commands.push(
                candidate
                    .commands
                    .iter()
                    .find(|command| command.id == "fixture.reload.keep")
                    .unwrap()
                    .clone(),
            );
            composed.append(rust, "managed editor", "Rust editor")?;
            Ok(())
        })
        .unwrap_err();
    assert!(error.to_string().contains("managed editor"));
    assert!(error.to_string().contains("Rust editor"));
    std::fs::remove_file(&marker).unwrap();
    services
        .execute_extension_command("fixture.reload.keep")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "After rebuild");

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &plugin_source(&marker, "Failed candidate", true, true),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    assert!(producer
        .startup_declarations(Some(&assembly), &|_| Ok(()))
        .is_err());
    std::fs::remove_file(&marker).unwrap();
    services
        .execute_extension_command("fixture.reload.keep")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "After rebuild");

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &plugin_source(&marker, "Invalid declaration", false, false)
            .replace("DockArea.Right", "(DockArea)999"),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    assert!(producer
        .startup_declarations(Some(&assembly), &|_| Ok(()))
        .is_err());
    std::fs::remove_file(&marker).unwrap();
    services
        .execute_extension_command("fixture.reload.keep")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "After rebuild");

    write(
        &fixture.path().join("FixturePlugin.cs"),
        &plugin_source(&marker, "Null declaration", false, false).replace(
            "\"fixture.reload.window\", \"Null declaration\"",
            "\"fixture.reload.window\", null!",
        ),
    );
    dotnet_build(&fixture.path().join("fixture.csproj"), fixture.path(), &[]);
    assert!(producer
        .startup_declarations(Some(&assembly), &|_| Ok(()))
        .is_err());
    std::fs::remove_file(&marker).unwrap();
    services
        .execute_extension_command("fixture.reload.keep")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "After rebuild");

    let without_plugin = producer.startup_declarations(None, &|_| Ok(())).unwrap();
    assert!(!without_plugin
        .commands
        .iter()
        .any(|entry| entry.id.starts_with("fixture.reload.")));
    assert!(!without_plugin
        .windows
        .iter()
        .any(|entry| entry.id == "fixture.reload.window"));
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            without_plugin,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    assert!(services
        .execute_extension_command("fixture.reload.keep")
        .unwrap_err()
        .contains("not registered"));
    assert_eq!(
        std::fs::read_to_string(marker.with_extension("disabled")).unwrap(),
        "Before rebuild\nConflicting candidate\nFailed candidate\nInvalid declaration\nNull declaration\nAfter rebuild\n",
    );
}

#[test]
fn rejected_managed_rebuild_preserves_uninvoked_private_dependency() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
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
    let source = plugin_source(&marker, "Private dependency", false, false)
        .replace(", \"Private dependency\"));", ", Helper.Value()));");
    write(&plugin, &source);
    dotnet_build(&project, fixture.path(), &[]);
    let assembly = fixture
        .path()
        .join(format!("bin/Debug/net10.0/{FIXTURE_ASSEMBLY}.dll"));
    let producer = CoreClrDeclarationProducer;
    producer
        .startup_declarations(Some(&assembly), &|_| Ok(()))
        .unwrap();
    assert!(!marker.exists());

    write(
        &helper_source,
        "public static class Helper { public static string Value() => \"rebuilt helper\"; }",
    );
    write(
        &plugin,
        &plugin_source(&marker, "Rejected dependency", false, true),
    );
    dotnet_build(&project, fixture.path(), &[]);
    assert!(producer
        .startup_declarations(Some(&assembly), &|_| Ok(()))
        .is_err());
    execute_command("fixture.reload.keep").unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "original helper");
    producer.startup_declarations(None, &|_| Ok(())).unwrap();
}
