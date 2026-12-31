//! A project's own `NuGet.Config` is a console warning of its own, whichever
//! way the Build Scripts that met it ends; one the engine generated is none.

use std::path::Path;

use crate::session::EditorSession;
use crate::state::ConsoleLevel;

const SCRIPT: &str = "using Acacia.Engine;\n\nnamespace NugetNotice;\n\npublic class Marker : AcaciaScript;\n";

const AUTHORED: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration>\n  <packageSources>\n  \
                        </packageSources>\n</configuration>\n";

/// A project that builds its C# scripts, with `script` as its one script and
/// `nuget_config` as its own `NuGet.Config` when there is one.
fn project(root: &Path, script: &str, nuget_config: Option<&str>) {
    let scripts = root.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(
        root.join("nuget-notice.acaprj"),
        "[project]\n[engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
    )
    .unwrap();
    std::fs::write(scripts.join("Marker.cs"), script).unwrap();
    if let Some(text) = nuget_config {
        std::fs::write(root.join("NuGet.Config"), text).unwrap();
    }
}

/// Build Scripts in the project at `root`: whether it built, and the console's
/// warnings about a NuGet configuration, with their source.
fn build_scripts(root: &Path) -> (bool, Vec<(String, String)>) {
    let (mut session, _) = EditorSession::open_project(root, None).unwrap();
    let built = session.build_scripts().is_success();
    let warnings = session
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.level == ConsoleLevel::Warn && entry.message.contains("NuGet configuration"))
        .map(|entry| (entry.message.clone(), entry.source.clone()))
        .collect();
    session.project_import_service().unwrap().shutdown().unwrap();
    (built, warnings)
}

/// The one warning names the file and what it has to hold.
fn assert_names_the_file(root: &Path, warnings: &[(String, String)]) {
    let [(message, source)] = warnings else {
        panic!("not one warning about the project's NuGet.Config: {warnings:?}");
    };
    assert_eq!(source, "scripting");
    assert!(
        message.starts_with(&root.join("NuGet.Config").display().to_string()),
        "{message}"
    );
    assert!(
        message.contains("in <packageSources>, <add key=\"Acacia\" value=\""),
        "{message}"
    );
    assert!(message.contains("<package pattern=\"Acacia.*\" />"), "{message}");
}

#[test]
fn a_projects_own_nuget_config_is_one_warning_and_a_generated_one_none() {
    let generated = tempfile::tempdir().unwrap();
    let generated = generated.path().canonicalize().unwrap();
    project(&generated, SCRIPT, None);
    let (built, warnings) = build_scripts(&generated);
    assert!(built);
    assert_eq!(warnings, []);
    assert!(generated.join("NuGet.Config").is_file());

    let authored = tempfile::tempdir().unwrap();
    let authored = authored.path().canonicalize().unwrap();
    project(&authored, SCRIPT, Some(AUTHORED));
    let (built, warnings) = build_scripts(&authored);
    assert!(built);
    assert_names_the_file(&authored, &warnings);
    assert_eq!(
        std::fs::read_to_string(authored.join("NuGet.Config")).unwrap(),
        AUTHORED
    );
}

/// The process reports the file once, at the first build that meets it: that
/// build failing still shows the warning.
#[test]
fn a_failed_first_build_still_warns_of_the_projects_own_nuget_config() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    project(&root, "this is not C#", Some(AUTHORED));

    let (built, warnings) = build_scripts(&root);
    assert!(!built);
    assert_names_the_file(&root, &warnings);
}
