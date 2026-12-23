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

fn write_project(project_dir: &Path, packages: &str, rest: &str) {
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            "[project]\nname = \"script-roles\"\nkind = \"tool\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [{packages}]\n{rest}"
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
    write_project(project, "\"acacia-script-cs\", \"acacia-post\"", "");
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
/// come. The project's editor plugin has no crate, which fails every build
/// that reaches it.
#[test]
fn builds_of_both_roles_leave_each_folder_its_own_code() {
    const BROKEN_PLUGIN: &str = "[editor_plugins]\nbroken = { path = \"editor\" }\n";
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

    write_project(&project, "\"acacia-script-cs\"", BROKEN_PLUGIN);
    let server = build(RuntimeRole::Server).unwrap();
    assert_eq!(server.output_dir, server_dir);
    assert_eq!(server.editor_metadata, None);
    assert!(server.info_message.contains("server"), "{}", server.info_message);
    assert_eq!(types(&server_dir), SERVER);
    assert!(
        !client_dir.exists() && !client_list.exists(),
        "a server's build wrote the client's output"
    );
    assert!(matches!(
        build(RuntimeRole::Client),
        Err(EditorProjectError::RustEditorBuildFailed(_))
    ));

    write_project(&project, "\"acacia-script-cs\"", "");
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
    write_project(project, "\"acacia-script-cs\"", "");
    for role in ROLES {
        let cancel = BuildCancelHandle::new();
        let result = run_build_scripts_blocking(&params(project, role), &cancel, |_| cancel.cancel());
        assert!(matches!(result, Err(EditorProjectError::BuildCancelled)), "{role:?}");
    }

    // A server runs no editor plugin, so one alone gives its build no work.
    write_project(project, "", "[editor_plugins]\nbroken = { path = \"editor\" }\n");
    let refused = run_build_scripts_blocking(
        &params(project, RuntimeRole::Server),
        &BuildCancelHandle::new(),
        |stage| panic!("a refused build reported {stage}"),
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
fn only_managed_scripts_give_a_server_a_script_build() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    let editor_plugin = "[editor_plugins]\ntools = { path = \"tools\" }\n";
    for (packages, rest, client, server) in [
        ("", "", false, false),
        ("", editor_plugin, true, false),
        ("\"acacia-script-cs\"", "", true, true),
        ("\"acacia-script-cs\"", editor_plugin, true, true),
    ] {
        write_project(project, packages, rest);
        assert_eq!(project_builds_scripts(project).unwrap(), client, "{packages} {rest}");
        assert_eq!(
            project_builds_server_scripts(project).unwrap(),
            server,
            "{packages} {rest}"
        );
    }
    std::fs::remove_file(project.join("acacia.toml")).unwrap();
    assert!(project_builds_server_scripts(project).is_err());
}
