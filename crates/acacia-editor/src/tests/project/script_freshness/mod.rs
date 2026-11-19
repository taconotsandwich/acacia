use std::time::Duration;

use super::*;

fn write_at(path: &Path, contents: &str, modified: SystemTime) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent directory");
    }
    std::fs::write(path, contents).expect("write fixture file");
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("reopen fixture file")
        .set_modified(modified)
        .expect("stamp fixture modification time");
}

/// Write a project-relative fixture file stamped at `modified`.
fn write_source(project: &Path, relative: &str, modified: SystemTime) {
    write_at(&project.join(relative), "", modified);
}

fn write_build_manifest(project: &Path, modified: SystemTime) {
    write_at(
        &project
            .join(EDITOR_SCRIPT_OUTPUT_DIR)
            .join(BEHAVIOR_MANIFEST_FILE),
        r#"{"schemaVersion":1,"behaviors":[]}"#,
        modified,
    );
}

fn epoch(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

#[test]
fn a_project_without_script_sources_never_needs_a_rebuild() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    assert_eq!(script_build_state(project), ScriptBuildState::NoSources);

    // An empty scripts tree, and one holding only non-source files, are both
    // still "no managed scripts".
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).expect("create scripts dir");
    write_source(project, "assets/scripts/csharp/README.md", epoch(10));
    write_source(project, "assets/scripts/rust/Cargo.toml", epoch(10));
    write_source(project, "assets/scripts/rust/Cargo.lock", epoch(10));
    write_source(project, "assets/scripts/rust/src/lib.rs", epoch(10));
    let state = script_build_state(project);
    assert_eq!(state, ScriptBuildState::NoSources);
    assert!(!state.needs_rebuild());

    // A build output without sources is not stale either.
    write_build_manifest(project, epoch(1));
    assert_eq!(script_build_state(project), ScriptBuildState::NoSources);
}

#[test]
fn sources_without_a_completed_build_report_never_built() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));

    let state = script_build_state(project);
    assert_eq!(state, ScriptBuildState::NeverBuilt);
    assert!(state.needs_rebuild());
}

#[test]
fn a_source_newer_than_the_build_manifest_is_stale() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
    write_source(project, "assets/scripts/csharp/Game.csproj", epoch(20));
    write_build_manifest(project, epoch(30));
    assert_eq!(script_build_state(project), ScriptBuildState::Fresh);

    // A source edited after the build wins, and is the one reported.
    write_source(project, "assets/scripts/csharp/nested/Enemy.cs", epoch(40));
    assert_eq!(
        script_build_state(project),
        ScriptBuildState::Stale {
            newest_source: project.join("assets/scripts/csharp/nested/Enemy.cs"),
        }
    );

    // The project file counts as a source: editing it alone goes stale.
    write_build_manifest(project, epoch(50));
    assert_eq!(script_build_state(project), ScriptBuildState::Fresh);
    write_source(project, "assets/scripts/csharp/Game.csproj", epoch(60));
    assert_eq!(
        script_build_state(project),
        ScriptBuildState::Stale {
            newest_source: project.join("assets/scripts/csharp/Game.csproj"),
        }
    );
}

/// The generators compile descriptors into C#, so a descriptor edit invalidates
/// the build output exactly as a `.cs` edit does. Each root is pinned
/// separately: an authored asset descriptor, an engine-written morph binding,
/// and the audio mixer settings.
#[test]
fn a_generator_descriptor_newer_than_the_build_manifest_is_stale() {
    for descriptor in [
        "assets/materials/CharacterSurface.acaciadata",
        "caches/bindings/morphs/Face.acaciadata",
        "settings/project/audio_mixer.acaciadata",
    ] {
        let temp = tempfile::tempdir().expect("create project root");
        let project = temp.path();
        write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
        write_source(project, descriptor, epoch(20));
        write_build_manifest(project, epoch(30));
        assert_eq!(
            script_build_state(project),
            ScriptBuildState::Fresh,
            "{descriptor} older than the build must not be stale"
        );

        write_source(project, descriptor, epoch(40));
        assert_eq!(
            script_build_state(project),
            ScriptBuildState::Stale {
                newest_source: project.join(descriptor),
            }
        );
    }
}

/// Only the mixer graph feeds a generator; the rest of `settings/project` is
/// runtime configuration the script build never reads, and editing it must not
/// ask the user for a rebuild that would change nothing.
#[test]
fn project_settings_beside_the_mixer_graph_are_not_script_sources() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
    write_build_manifest(project, epoch(20));
    write_source(
        project,
        "settings/project/render_layers.acaciadata",
        epoch(30),
    );
    write_source(project, "settings/user/editor.acaciadata", epoch(30));

    assert_eq!(script_build_state(project), ScriptBuildState::Fresh);
}

#[test]
fn build_intermediates_under_the_source_tree_do_not_count_as_sources() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
    write_build_manifest(project, epoch(20));
    for intermediate in BUILD_INTERMEDIATE_DIRS {
        write_source(
            project,
            &format!("assets/scripts/csharp/{intermediate}/Debug/Generated.cs"),
            epoch(30),
        );
    }

    assert_eq!(script_build_state(project), ScriptBuildState::Fresh);
}

#[test]
fn a_build_at_the_same_instant_as_its_sources_is_fresh() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
    write_build_manifest(project, epoch(10));

    let state = script_build_state(project);
    assert_eq!(state, ScriptBuildState::Fresh);
    assert!(!state.needs_rebuild());
}

#[test]
fn built_assembly_respects_the_selected_entry_project_and_assembly_name() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let manifest = "[project]\nname = \"assembly-selection\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[scripting]\nentry_assembly = \"Chosen.Game\"\n";
    write_at(&root.join("acacia.toml"), manifest, epoch(1));
    assert_eq!(built_script_assembly(root).unwrap(), None);
    for (project, assembly) in [("A", "Other.Game"), ("B", "Chosen.Game")] {
        write_at(
            &root
                .join("assets/scripts/csharp")
                .join(format!("{project}.csproj")),
            &format!(
                "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><AssemblyName>{assembly}</AssemblyName></PropertyGroup></Project>"
            ),
            epoch(2),
        );
        write_at(
            &root
                .join(EDITOR_SCRIPT_OUTPUT_DIR)
                .join(format!("{assembly}.dll")),
            "built assembly fixture",
            epoch(3),
        );
    }
    assert_eq!(
        built_script_assembly(root).unwrap(),
        Some(root.join(EDITOR_SCRIPT_OUTPUT_DIR).join("Chosen.Game.dll"))
    );
    std::fs::remove_file(root.join(EDITOR_SCRIPT_OUTPUT_DIR).join("Chosen.Game.dll")).unwrap();
    assert_eq!(built_script_assembly(root).unwrap(), None);
}
