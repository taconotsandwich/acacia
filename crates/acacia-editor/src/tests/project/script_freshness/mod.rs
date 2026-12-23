use acacia_paths::EDITOR_SCRIPTS_NATIVE_DIR;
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

fn write_manifest(project: &Path, packages: &[&str], entry_assembly: Option<&str>) {
    let package_list = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let scripting = entry_assembly
        .map(|entry| format!("\n[scripting]\nentry_assembly = \"{entry}\"\n"))
        .unwrap_or_default();
    write_at(
        &project.join("acacia.toml"),
        &format!(
            "[project]\nname = \"freshness-test\"\n\
             [engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [{package_list}]\n{scripting}"
        ),
        epoch(1),
    );
}

fn write_csharp_project(project: &Path, csproj_modified: SystemTime) {
    write_manifest(project, &["acacia-script-cs"], None);
    write_at(
        &project.join("assets/scripts/csharp/Game.csproj"),
        concat!(
            "<Project Sdk=\"Acacia.Sdk\">",
            "<PropertyGroup><AssemblyName>GameAssembly</AssemblyName></PropertyGroup>",
            "</Project>",
        ),
        csproj_modified,
    );
}

fn write_build_manifest(project: &Path, modified: SystemTime) {
    write_build_manifest_in(&project.join(EDITOR_SCRIPTS_NATIVE_DIR), modified);
}

fn write_build_manifest_in(output_dir: &Path, modified: SystemTime) {
    write_at(
        &output_dir.join(BEHAVIOR_MANIFEST_FILE),
        &format!(
            r#"{{"schemaVersion":{schema},"behaviors":[]}}"#,
            schema = acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA
        ),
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
    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::NoSources
    );

    // An empty scripts tree, and one holding only non-source files, are both
    // still "no managed scripts".
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).expect("create scripts dir");
    write_source(project, "assets/scripts/csharp/README.md", epoch(10));
    write_source(project, "assets/scripts/rust/Cargo.toml", epoch(10));
    write_source(project, "assets/scripts/rust/Cargo.lock", epoch(10));
    write_source(project, "assets/scripts/rust/src/lib.rs", epoch(10));
    let state = script_build_state(project, RuntimeRole::Client);
    assert_eq!(state, ScriptBuildState::NoSources);
    assert!(!state.needs_rebuild());

    // A build output without sources is not stale either.
    write_build_manifest(project, epoch(1));
    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::NoSources
    );
}

#[test]
fn sources_without_a_completed_build_report_never_built() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_csharp_project(project, epoch(5));
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));

    let state = script_build_state(project, RuntimeRole::Client);
    assert_eq!(state, ScriptBuildState::NeverBuilt);
    assert!(state.needs_rebuild());
}

#[test]
fn a_source_newer_than_the_build_manifest_is_stale() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_manifest(project, &["acacia-script-cs"], None);
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
    write_source(project, "assets/scripts/csharp/Game.csproj", epoch(20));
    write_build_manifest(project, epoch(30));
    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::Fresh
    );

    // A source edited after the build wins, and is the one reported.
    write_source(project, "assets/scripts/csharp/nested/Enemy.cs", epoch(40));
    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::Stale {
            newest_source: project.join("assets/scripts/csharp/nested/Enemy.cs"),
        }
    );

    // The project file counts as a source: editing it alone goes stale.
    write_build_manifest(project, epoch(50));
    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::Fresh
    );
    write_source(project, "assets/scripts/csharp/Game.csproj", epoch(60));
    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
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
        write_csharp_project(project, epoch(5));
        write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
        write_source(project, descriptor, epoch(20));
        write_build_manifest(project, epoch(30));
        assert_eq!(
            script_build_state(project, RuntimeRole::Client),
            ScriptBuildState::Fresh,
            "{descriptor} older than the build must not be stale"
        );

        write_source(project, descriptor, epoch(40));
        assert_eq!(
            script_build_state(project, RuntimeRole::Client),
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
    write_csharp_project(project, epoch(5));
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
    write_build_manifest(project, epoch(20));
    write_source(project, "settings/project/render_layers.acaciadata", epoch(30));
    write_source(project, "settings/user/editor.acaciadata", epoch(30));

    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::Fresh
    );
}

#[test]
fn build_intermediates_under_the_source_tree_do_not_count_as_sources() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_csharp_project(project, epoch(5));
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
    write_build_manifest(project, epoch(20));
    for intermediate in BUILD_INTERMEDIATE_DIRS {
        write_source(
            project,
            &format!("assets/scripts/csharp/{intermediate}/Debug/Generated.cs"),
            epoch(30),
        );
    }

    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::Fresh
    );
}

#[test]
fn a_build_at_the_same_instant_as_its_sources_is_fresh() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_csharp_project(project, epoch(10));
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
    write_build_manifest(project, epoch(10));

    let state = script_build_state(project, RuntimeRole::Client);
    assert_eq!(state, ScriptBuildState::Fresh);
    assert!(!state.needs_rebuild());
}

#[test]
fn a_scriptless_project_with_acaciadata_or_stray_sources_never_needs_a_rebuild() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_manifest(project, &["acacia-rendering2d"], None);
    write_source(project, "assets/materials/Surface.acaciadata", epoch(10));
    write_source(project, "caches/bindings/morphs/Face.acaciadata", epoch(10));
    write_source(project, "settings/project/audio_mixer.acaciadata", epoch(10));
    write_source(project, "assets/scripts/csharp/Game.csproj", epoch(10));
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));

    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::NoSources
    );
}

#[test]
fn csharp_enabled_without_an_entry_csproj_is_scriptless() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_manifest(project, &["acacia-script-cs"], None);
    write_source(project, "assets/materials/Surface.acaciadata", epoch(10));
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));

    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::NoSources
    );
}

#[test]
fn an_implicit_empty_csharp_scaffold_counts_as_scriptless() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_csharp_project(project, epoch(10));
    write_source(project, "assets/materials/Surface.acaciadata", epoch(20));
    write_source(project, "caches/bindings/morphs/Face.acaciadata", epoch(20));
    write_source(project, "settings/project/audio_mixer.acaciadata", epoch(20));
    // Generated intermediates must not count as authored C# sources.
    write_source(project, "assets/scripts/csharp/obj/Debug/Generated.cs", epoch(20));

    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::NoSources
    );
}

#[test]
fn each_role_compares_the_sources_with_its_own_build() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    let states = || [RuntimeRole::Client, RuntimeRole::Server].map(|role| script_build_state(project, role));
    assert_eq!(states(), [ScriptBuildState::NoSources, ScriptBuildState::NoSources]);

    write_csharp_project(project, epoch(10));
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(10));
    assert_eq!(states(), [ScriptBuildState::NeverBuilt, ScriptBuildState::NeverBuilt]);
    write_build_manifest(project, epoch(20));
    assert_eq!(states(), [ScriptBuildState::Fresh, ScriptBuildState::NeverBuilt]);
    let server = editor_server_scripts_native_dir(project);
    write_build_manifest_in(&server, epoch(20));
    assert_eq!(states(), [ScriptBuildState::Fresh, ScriptBuildState::Fresh]);

    write_source(project, "assets/scripts/csharp/Player.cs", epoch(30));
    let stale = ScriptBuildState::Stale {
        newest_source: project.join("assets/scripts/csharp/Player.cs"),
    };
    assert_eq!(states(), [stale.clone(), stale.clone()]);
    write_build_manifest_in(&server, epoch(40));
    assert_eq!(states(), [stale, ScriptBuildState::Fresh]);
}

#[test]
fn a_generator_only_project_must_name_its_entry_explicitly() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_manifest(project, &["acacia-script-cs"], Some("GameAssembly"));
    write_at(
        &project.join("assets/scripts/csharp/Game.csproj"),
        concat!(
            "<Project Sdk=\"Acacia.Sdk\">",
            "<PropertyGroup><AssemblyName>GameAssembly</AssemblyName></PropertyGroup>",
            "</Project>",
        ),
        epoch(10),
    );
    write_source(project, "assets/materials/Surface.acaciadata", epoch(20));

    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::NeverBuilt
    );
    write_build_manifest(project, epoch(30));
    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::Fresh
    );
    write_source(project, "assets/materials/Surface.acaciadata", epoch(40));
    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::Stale {
            newest_source: project.join("assets/materials/Surface.acaciadata"),
        }
    );
}

#[test]
fn ambiguous_or_unmatched_multi_project_layouts_do_not_trigger_freshness_rebuild() {
    let temp = tempfile::tempdir().expect("create project root");
    let project = temp.path();
    write_manifest(project, &["acacia-script-cs"], None);
    for (file, assembly) in [("A.csproj", "Alpha"), ("B.csproj", "Beta")] {
        write_at(
            &project.join("assets/scripts/csharp").join(file),
            &format!(
                "<Project Sdk=\"Acacia.Sdk\">\
                 <PropertyGroup><AssemblyName>{assembly}</AssemblyName></PropertyGroup>\
                 </Project>"
            ),
            epoch(10),
        );
    }
    write_source(project, "assets/scripts/csharp/Player.cs", epoch(15));
    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::NoSources
    );

    write_manifest(project, &["acacia-script-cs"], Some("Beta"));
    assert_eq!(
        script_build_state(project, RuntimeRole::Client),
        ScriptBuildState::NeverBuilt
    );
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
            &root.join("assets/scripts/csharp").join(format!("{project}.csproj")),
            &format!(
                "<Project Sdk=\"Acacia.Sdk\"><PropertyGroup><AssemblyName>{assembly}</AssemblyName></PropertyGroup></Project>"
            ),
            epoch(2),
        );
        write_at(
            &root.join(EDITOR_SCRIPTS_NATIVE_DIR).join(format!("{assembly}.dll")),
            "built assembly fixture",
            epoch(3),
        );
    }
    assert_eq!(
        built_script_assembly(root).unwrap(),
        Some(root.join(EDITOR_SCRIPTS_NATIVE_DIR).join("Chosen.Game.dll"))
    );
    std::fs::remove_file(root.join(EDITOR_SCRIPTS_NATIVE_DIR).join("Chosen.Game.dll")).unwrap();
    assert_eq!(built_script_assembly(root).unwrap(), None);
}
