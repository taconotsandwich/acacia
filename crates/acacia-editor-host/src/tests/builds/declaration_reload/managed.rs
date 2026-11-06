use super::*;

const PLUGIN: &str = include_str!("managed_plugin.cs");

fn project(marker: &Path) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"managed-shell-reload\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
    )
    .unwrap();
    let scripts = project.path().join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).unwrap();
    let editor = PathBuf::from(
        std::env::var_os("ACACIA_EDITOR_DOTNET_DIR")
            .expect("the host declaration gate requires its managed editor fixture"),
    )
    .join("Acacia.Editor.dll");
    let editor = editor
        .to_str()
        .unwrap()
        .replace('&', "&amp;")
        .replace('<', "&lt;");
    std::fs::write(scripts.join("Reload.csproj"), format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup>\
         <ItemGroup><Reference Include=\"Acacia.Editor\"><HintPath>{editor}</HintPath></Reference></ItemGroup></Project>",
    )).unwrap();
    std::fs::write(
        scripts.join("ReloadPlugin.cs"),
        source(marker, "first", "First"),
    )
    .unwrap();
    project
}

fn source(marker: &Path, id: &str, title: &str) -> String {
    PLUGIN.replace("first", id).replace("First", title).replace(
        "MARKER_PATH",
        &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
    )
}

fn assert_command(marker: &Path, id: &str, title: &str) {
    crate::managed_editor::execute_command(&format!("shell.reload.{id}")).unwrap();
    assert_eq!(std::fs::read_to_string(marker).unwrap(), title);
}

#[test]
#[ignore = "rebuilds a real C# project through the editor service completion queue"]
fn managed_rebuild_completion_refreshes_declarations_and_callbacks_without_restart() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let markers = tempfile::tempdir().unwrap();
    let marker = markers.path().join("invocation.txt");
    let project = project(&marker);
    let source_path = project.path().join("assets/scripts/csharp/ReloadPlugin.cs");
    let mut shell = BuildFixtureHost::new(project.path());

    assert_eq!(
        shell.rebuild(BuildFixture::Scripts),
        EditorJobStatus::Succeeded
    );
    shell.assert_generation(Some(("first", "First")));
    assert_command(&marker, "first", "First");
    assert_eq!(
        shell.session.borrow().component_editors(),
        ["script://GameAssembly/Reload.ReloadComponent"]
    );
    let assembly = acacia_editor::project::built_script_assembly(project.path())
        .unwrap()
        .unwrap();

    std::fs::write(&source_path, source(&marker, "second", "Second")).unwrap();
    assert_eq!(
        shell.rebuild(BuildFixture::Scripts),
        EditorJobStatus::Succeeded
    );
    shell.assert_generation(Some(("second", "Second")));
    assert_command(&marker, "second", "Second");
    assert!(crate::managed_editor::execute_command("shell.reload.first").is_err());
    assert_eq!(
        acacia_editor::project::built_script_assembly(project.path())
            .unwrap()
            .unwrap(),
        assembly
    );
    let active = shell.declarations.borrow().clone();

    std::fs::write(&source_path, "this is not valid C#").unwrap();
    assert_eq!(
        shell.rebuild(BuildFixture::Scripts),
        EditorJobStatus::Failed
    );
    assert_eq!(*shell.declarations.borrow(), active);
    shell.assert_generation(Some(("second", "Second")));
    assert_command(&marker, "second", "Second");

    // A static declaration the editor cannot take rejects the whole candidate
    // before any of its code runs, so the running session keeps its hooks'
    // registrations and callbacks.
    let rejected_warning_count = |shell: &BuildFixtureHost| {
        shell
            .session
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| {
                entry.level == acacia_editor::state::ConsoleLevel::Warn
                    && entry
                        .message
                        .contains("Reloading editor plugins after script rebuild failed:")
                    && entry.message.contains("Managed/Show Managed Editor Info")
            })
            .count()
    };
    let before_rejection = rejected_warning_count(&shell);
    let rejected = source(&marker, "rejected", "Rejected").replace(
        "// STATIC_MENU_ITEM",
        "[MenuItem(\"Managed/Show Managed Editor Info\")] private static void Duplicate() { }",
    );
    std::fs::write(&source_path, rejected).unwrap();
    assert_eq!(
        shell.rebuild(BuildFixture::Scripts),
        EditorJobStatus::Succeeded
    );
    assert_eq!(*shell.declarations.borrow(), active);
    shell.assert_generation(Some(("second", "Second")));
    assert_command(&marker, "second", "Second");
    assert!(crate::managed_editor::execute_command("shell.reload.rejected").is_err());
    assert_eq!(rejected_warning_count(&shell), before_rejection + 1);

    std::fs::write(&source_path, "").unwrap();
    assert_eq!(
        shell.rebuild(BuildFixture::Scripts),
        EditorJobStatus::Succeeded
    );
    shell.assert_generation(None);
    assert!(crate::managed_editor::execute_command("shell.reload.second").is_err());
    assert!(shell.session.borrow().component_editors().is_empty());
}
