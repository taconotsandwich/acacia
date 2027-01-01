//! A project's scripts are compiled once per role: the client's into the
//! folder the editor loads, the server's into its own.

use super::*;
use crate::project::build::ScriptBuildTarget;

const ROLES: [RuntimeRole; 2] = [RuntimeRole::Client, RuntimeRole::Server];

/// A script only a server compiles, one only a client does and one only the
/// editor does, which runs a client's scripts and none of a server's.
const ROLE_SCRIPTS: &str = "\
using Acacia.Engine;

namespace ScriptRoles;

#if ACACIA_SERVER
public class ServerOnlyMarker : AcaciaScript;
#else
public class ClientOnlyMarker : AcaciaScript;
#endif

#if ACACIA_EDITOR
public class EditorMarker : AcaciaScript;
#endif
";

fn write_project(project_dir: &Path, packages: &str) {
    std::fs::write(
        project_dir.join("script-roles.acaprj"),
        format!(
            "[project]\nkind = \"tool\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [{packages}]\n"
        ),
    )
    .unwrap();
}

fn params(project_dir: &Path, role: RuntimeRole) -> BuildScriptsParams {
    BuildScriptsParams {
        project_dir: project_dir.to_owned(),
        role,
    }
}

#[test]
fn each_role_has_its_own_defines_and_folders() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    write_project(project, "\"acacia-script-cs\", \"acacia-post\"");
    let packages = managed_packages_for_manifest(&ProjectManifest::load(project).unwrap()).unwrap();
    let [client, server] = ROLES.map(|role| ScriptBuildTarget::new(project, &packages, role));

    assert_eq!(
        client,
        ScriptBuildTarget {
            package_defines: acacia_engine_packages::managed_engine_package_defines(&packages),
            output_dir: acacia_paths::editor_scripts_native_dir(project),
            metadata_assembly_list: acacia_paths::editor_script_metadata_assembly_list(project),
        }
    );
    assert_eq!(
        server.output_dir,
        acacia_paths::editor_server_scripts_native_dir(project)
    );
    assert_eq!(
        server.metadata_assembly_list,
        acacia_paths::editor_server_script_metadata_assembly_list(project)
    );
    // Post effects run in no server, so its C# is compiled without them.
    let defined =
        |target: &ScriptBuildTarget, name: &str| target.package_defines.split(';').any(|define| define == name);
    for name in [
        "ACACIA_ENGINE_PACKAGE_FILTERED",
        "ACACIA_ENGINE_PACKAGE_ACACIA_SCRIPT_CS",
    ] {
        assert!(defined(&client, name) && defined(&server, name), "{name}");
    }
    assert!(defined(&client, "ACACIA_ENGINE_PACKAGE_ACACIA_POST"));
    assert!(!defined(&server, "ACACIA_ENGINE_PACKAGE_ACACIA_POST"));
    assert!(!defined(&client, "ACACIA_SERVER"));
    assert!(defined(&server, "ACACIA_SERVER"));
}

/// Both roles compile through one intermediate folder, in whatever order they
/// come.
#[test]
fn builds_of_both_roles_leave_each_folder_its_own_code() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).unwrap();
    std::fs::write(project.join("assets/scripts/csharp/Roles.cs"), ROLE_SCRIPTS).unwrap();
    let [client_dir, server_dir] = [
        acacia_paths::editor_scripts_native_dir(&project),
        acacia_paths::editor_server_scripts_native_dir(&project),
    ];
    let client_list = acacia_paths::editor_script_metadata_assembly_list(&project);
    let server_list = acacia_paths::editor_server_script_metadata_assembly_list(&project);
    let build = |role: RuntimeRole| {
        let outcome = run_build_scripts_blocking(&params(&project, role), &BuildCancelHandle::new(), |_| {})?;
        assert_eq!(
            outcome.script_assembly_path.as_deref(),
            Some(outcome.output_dir.join("GameAssembly.dll").as_path())
        );
        Ok::<_, EditorProjectError>(outcome)
    };
    let types = |output_dir: &Path| {
        let assembly = std::fs::read(output_dir.join("GameAssembly.dll")).unwrap();
        let behaviors =
            std::fs::read_to_string(output_dir.join(crate::project::scripts::BEHAVIOR_MANIFEST_FILE)).unwrap();
        ["ClientOnlyMarker", "ServerOnlyMarker", "EditorMarker"].map(|name| {
            let compiled = assembly.windows(name.len()).any(|window| window == name.as_bytes());
            assert_eq!(compiled, behaviors.contains(name), "{name} in {}", output_dir.display());
            compiled
        })
    };
    const CLIENT: [bool; 3] = [true, false, true];
    const SERVER: [bool; 3] = [false, true, false];

    write_project(&project, "\"acacia-script-cs\"");
    let server = build(RuntimeRole::Server).unwrap();
    assert_eq!(server.output_dir, server_dir);
    assert_eq!(server.editor_metadata, None);
    assert!(server.info_message.contains("server"), "{}", server.info_message);
    assert_eq!(types(&server_dir), SERVER);
    assert!(
        !client_dir.exists() && !client_list.exists(),
        "a server's build wrote the client's output"
    );

    let client = build(RuntimeRole::Client).unwrap();
    assert_eq!(client.output_dir, client_dir);
    let behaviors = client.editor_metadata.unwrap().behaviors;
    let mut names = behaviors
        .iter()
        .map(|behavior| behavior.simple_name.as_str())
        .collect::<Vec<_>>();
    names.sort_unstable();
    assert_eq!(names, ["ClientOnlyMarker", "EditorMarker"]);
    assert_eq!(types(&client_dir), CLIENT);
    assert_eq!(types(&server_dir), SERVER);

    let clients_files = [client_list.clone(), client_dir.join("GameAssembly.dll")];
    let written = || clients_files.each_ref().map(|path| std::fs::read(path).unwrap());
    let before = written();
    build(RuntimeRole::Server).unwrap();
    assert_eq!(before, written(), "a server's build changed what the editor holds");
    assert_eq!(types(&client_dir), CLIENT);
    assert_eq!(types(&server_dir), SERVER);
    let listed = |list: &Path, assembly: &Path| {
        std::fs::read_to_string(list)
            .unwrap()
            .lines()
            .any(|line| Path::new(line) == assembly)
    };
    assert!(listed(&client_list, &client_dir.join("GameAssembly.dll")));
    assert!(listed(&server_list, &server_dir.join("GameAssembly.dll")));
    assert!(!listed(&server_list, &client_dir.join("GameAssembly.dll")));
}

#[test]
fn a_canceled_build_is_canceled_and_a_failed_one_names_the_server() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    write_project(project, "\"acacia-script-cs\"");
    for role in ROLES {
        let cancel = BuildCancelHandle::new();
        let result = run_build_scripts_blocking(&params(project, role), &cancel, |_| cancel.cancel());
        assert!(matches!(result, Err(EditorProjectError::BuildCancelled)), "{role:?}");
    }

    // A project without C# scripting gives a server's build no work.
    write_project(project, "");
    let refused = run_build_scripts_blocking(
        &params(project, RuntimeRole::Server),
        &BuildCancelHandle::new(),
        |progress| panic!("a refused build reported {progress:?}"),
    )
    .unwrap_err();
    assert!(
        matches!(&refused, EditorProjectError::ServerBuildFailed(error)
            if matches!(**error, EditorProjectError::EnginePackageDisabled("acacia-script-cs"))),
        "{refused}"
    );
    assert!(
        refused.to_string().starts_with("the server build failed: "),
        "{refused}"
    );
}

#[test]
fn only_managed_scripts_give_a_project_a_script_build() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    for (packages, builds) in [("", false), ("\"acacia-script-cs\"", true)] {
        write_project(project, packages);
        assert_eq!(project_builds_scripts(project).unwrap(), builds, "{packages}");
    }
    std::fs::remove_file(project.join("script-roles.acaprj")).unwrap();
    assert!(project_builds_scripts(project).is_err());
}

const EDITOR_WINDOW_SCRIPT: &str = "\
using Acacia.Engine;
#if ACACIA_EDITOR
using Acacia.Editor;
using Acacia.Editor.Windows;
#endif

namespace EditorWindowFixture;

public class GameplayMarker : AcaciaScript;

#if ACACIA_EDITOR
[EditorWindow(
    \"fixture.sample-window\",
    DisplayName = \"Sample Window\",
    Category = \"Fixture\",
    Dock = DockArea.Center)]
public sealed class SampleEditorWindow : EditorWindow
{
    [MenuItem(\"Window/Fixture/Sample\")]
    public static void ShowWindow() => EditorWindows.Open<SampleEditorWindow>();
}
#endif
";

#[test]
fn editor_scripts_with_editor_window_and_attributes_build_without_copying_editor_dll() {
    let _editor_dir = super::managed_importers::build_editor();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    write_project(&project, "\"acacia-script-cs\"");
    let scripts_dir = project.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(scripts_dir.join("EditorToolWindow.cs"), EDITOR_WINDOW_SCRIPT).unwrap();

    let client = run_build_scripts_blocking(
        &params(&project, RuntimeRole::Client),
        &BuildCancelHandle::new(),
        |_| {},
    )
    .expect("editor script build with EditorWindow and Acacia.Editor attributes must succeed");

    let client_dir = client.output_dir;
    let client_assembly = std::fs::read(client_dir.join("GameAssembly.dll")).unwrap();
    assert!(
        client_assembly
            .windows("SampleEditorWindow".len())
            .any(|window| window == b"SampleEditorWindow"),
        "editor build must compile SampleEditorWindow"
    );
    assert!(
        !client_dir.join("Acacia.Editor.dll").exists(),
        "Acacia.Editor.dll must not be copied into the built script output"
    );
    let behaviors = client.editor_metadata.unwrap().behaviors;
    assert!(
        behaviors.iter().any(|entry| entry.simple_name == "GameplayMarker"),
        "editor build must extract GameplayMarker behavior metadata: {behaviors:?}"
    );

    let server = run_build_scripts_blocking(
        &params(&project, RuntimeRole::Server),
        &BuildCancelHandle::new(),
        |_| {},
    )
    .expect("server build must succeed when editor window is behind ACACIA_EDITOR");
    let server_assembly = std::fs::read(server.output_dir.join("GameAssembly.dll")).unwrap();
    assert!(
        !server_assembly
            .windows("SampleEditorWindow".len())
            .any(|window| window == b"SampleEditorWindow"),
        "server build must exclude SampleEditorWindow"
    );
    assert!(
        !server.output_dir.join("Acacia.Editor.dll").exists(),
        "Acacia.Editor.dll must not be copied into the server script output"
    );
}
