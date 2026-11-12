use super::*;

#[test]
fn window_state_reads_inherited_public_fields_from_a_package_assembly() {
    use crate::managed_editor::{bootstrap::coreclr_declarations, paths::EditorPluginPaths};
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let package = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let dotnet = managed_editor_dir();
    let package_project = package.path().join("package.csproj");
    write(
        &package_project,
        &fixture_project(&dotnet).replace(FIXTURE_ASSEMBLY, "WindowPackage"),
    );
    write(
        &package.path().join("Base.cs"),
        r#"
using Acacia.Editor.Windows;
using Acacia.Engine;
namespace Package;
public abstract class BaseWindow : EditorWindow {
    public int kept = 1;
    protected void Set(int value) => kept = value;
    protected int Get() => kept;
}
"#,
    );
    dotnet_build(&package_project, package.path(), &[]);
    let package_dll = package.path().join("bin/Debug/net10.0/WindowPackage.dll");
    let marker = project.path().join("value.txt");
    let project_file = fixture_project(&dotnet).replace(
        "</ItemGroup>",
        &format!(
            "<Reference Include=\"WindowPackage\"><HintPath>{}</HintPath></Reference></ItemGroup>",
            package_dll.display()
        ),
    );
    let csproj = project.path().join("fixture.csproj");
    write(&csproj, &project_file);
    write(&project.path().join("Window.cs"), &r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("package")]
public sealed class Window : Package.BaseWindow {
    [MenuItem("Tests/Set")] public static void SetValue() => EditorWindows.Open<Window>().Set(42);
    [MenuItem("Tests/Read")] public static void ReadValue() => System.IO.File.WriteAllText(MARKER, EditorWindows.Open<Window>().Get().ToString());
}
"#.replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap()));
    dotnet_build(&csproj, project.path(), &[]);
    let paths = EditorPluginPaths {
        state: None,
        engine_packages: Vec::new(),
        packages: vec![package_dll.to_str().unwrap().to_owned()],
        project: Some(
            project
                .path()
                .join(format!("bin/Debug/net10.0/{FIXTURE_ASSEMBLY}.dll"))
                .to_str()
                .unwrap()
                .to_owned(),
        ),
    };
    let services = super::windows::window_services();
    let install = || {
        let document = coreclr_declarations(
            &paths,
            &|_| Ok(()),
            &crate::managed_editor::NativeLibraries::new,
        )
        .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    };
    install();
    services
        .execute_extension_command("menu:Tests/Set")
        .unwrap();
    install();
    services
        .execute_extension_command("menu:Tests/Read")
        .unwrap();
    assert_eq!(std::fs::read_to_string(marker).unwrap(), "42");
    services.shutdown_with_host();
}

#[test]
fn window_state_preserves_private_fields_and_shared_reference_graphs() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("fields.txt");
    let source = include_str!("window_serialization.cs").replace(
        "MARKER",
        &serde_json::to_string(marker.to_str().unwrap()).unwrap(),
    );
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &source);
    let services = super::windows::window_services();
    let install = || {
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    };
    install();
    services.dock().borrow_mut().open_or_select_panel("codec");
    services.sync_extension_windows();
    services
        .execute_extension_command("menu:Tests/Set Fields")
        .unwrap();
    services
        .execute_extension_command("menu:Tests/Read Fields")
        .unwrap();
    let expected = "42|private|True|True|True|True|9|3|True";
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), expected);
    install();
    services.sync_extension_windows();
    services
        .execute_extension_command("menu:Tests/Read Fields")
        .unwrap();
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), expected);
    services.shutdown_with_host();
}
