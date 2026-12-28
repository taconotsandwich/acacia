use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use super::*;

fn valid_node_file() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Tree"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    )
}

#[test]
fn valid_file_is_accepted_without_rewriting_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("world.acacia");
    let source = valid_node_file();
    std::fs::write(&path, source.as_bytes()).unwrap();

    cmd_validate_node(&path, None).unwrap();

    assert_eq!(std::fs::read(path).unwrap(), source.as_bytes());
}

#[test]
fn invalid_file_reports_the_requested_path_label() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("staged-node");
    std::fs::write(&path, "not a node file").unwrap();

    let error = cmd_validate_node(&path, Some("assets/world.acacia")).unwrap_err();

    assert!(matches!(error, CliError::NodeParse { ref label, .. } if label == "assets/world.acacia"));
}

#[test]
fn a_node_role_and_its_field_are_known_in_every_build() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("world.acacia");
    let with_field = |field: &str| {
        format!(
            "{}\n[node.components.NodeRole]\n{field} = \"server\"\n",
            valid_node_file()
        )
    };

    std::fs::write(&path, with_field("role")).unwrap();
    cmd_validate_node(&path, None).unwrap();

    std::fs::write(&path, with_field("team")).unwrap();
    let CliError::ValidationIssues { issues } = cmd_validate_node(&path, None).unwrap_err() else {
        panic!("expected ValidationIssues");
    };
    let issues = issues.join("\n");
    for named in ["Root", "NodeRole", "team"] {
        assert!(issues.contains(named), "{named}: {issues}");
    }
}

fn check_args(path: Option<PathBuf>, project: PathBuf) -> crate::check::CheckArgs {
    crate::check::CheckArgs {
        path,
        project,
        path_label: None,
        json: false,
        watch: false,
        #[cfg(feature = "build")]
        dlc: None,
        #[cfg(feature = "build")]
        against: None,
    }
}

fn directional_light_with_text_casts_shadows() -> String {
    format!(
        r#"[node_file]
id = "970d7a7d-b4bd-49b3-9eb4-e15172f8f039"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "c7c09921-4f8c-4c18-bf44-5327e97c6c87"
name = "Directional Light"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
atmosphere_light = "None"
color = [1.0, 1.0, 1.0]
intensity = 100000.0
casts_shadows = "yes"
contact_shadows = false
angular_diameter = 0.53
shadow_resolution = 1024
"#
    )
}

#[cfg(all(feature = "build", feature = "acacia-rendering3d"))]
fn valid_directional_light() -> String {
    format!(
        r#"[node_file]
id = "970d7a7d-b4bd-49b3-9eb4-e15172f8f039"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "c7c09921-4f8c-4c18-bf44-5327e97c6c87"
name = "Directional Light"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
atmosphere_light = "None"
color = [1.0, 1.0, 1.0]
intensity = 100000.0
casts_shadows = true
contact_shadows = false
angular_diameter = 0.53
shadow_resolution = 1024
__acacia = {{ enabled = true }}
"#
    )
}

#[cfg(all(feature = "build", feature = "acacia-rendering3d"))]
#[test]
fn check_rejects_directional_light_with_text_casts_shadows_across_modes() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"light-check\"\n[engine.packages]\nenabled = [\"acacia-rendering3d\"]\n",
    )
    .unwrap();
    let worlds_dir = project.join("assets/worlds");
    std::fs::create_dir_all(&worlds_dir).unwrap();
    let world_path = worlds_dir.join("main.acacia");
    std::fs::write(&world_path, directional_light_with_text_casts_shadows()).unwrap();

    let expected_runtime_error = "component deserialization error: \
        acacia_light3d::components::DirectionalLight3D: invalid type: string \"yes\", expected a boolean";

    let CliError::ValidationIssues { issues } =
        cmd_validate_node(&world_path, Some("assets/worlds/main.acacia")).unwrap_err()
    else {
        panic!("expected ValidationIssues");
    };
    let file_err = issues.join("\n");
    assert!(file_err.contains("assets/worlds/main.acacia"), "{file_err}");
    assert!(file_err.contains("Directional Light"), "{file_err}");
    assert!(file_err.contains(expected_runtime_error), "{file_err}");

    for (mode, args) in [
        (
            "single file",
            check_args(Some(world_path.clone()), project.to_path_buf()),
        ),
        ("directory", check_args(Some(worlds_dir.clone()), project.to_path_buf())),
        ("project", check_args(None, project.to_path_buf())),
    ] {
        let CliError::ValidationIssues { issues } = crate::check::cmd_check(args).unwrap_err() else {
            panic!("{mode}: expected ValidationIssues");
        };
        let error = issues.join("\n");
        assert!(error.contains("main.acacia"), "{mode} must name file: {error}");
        assert!(error.contains("Directional Light"), "{mode} must name node: {error}");
        assert!(
            error.contains(expected_runtime_error),
            "{mode} must report runtime error: {error}"
        );
    }
}

#[cfg(all(feature = "build", feature = "acacia-rendering3d"))]
#[test]
fn check_accepts_valid_current_shape_directional_light_across_modes() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"light-check\"\n[engine.packages]\nenabled = [\"acacia-rendering3d\"]\n",
    )
    .unwrap();
    let worlds_dir = project.join("assets/worlds");
    std::fs::create_dir_all(&worlds_dir).unwrap();
    let world_path = worlds_dir.join("main.acacia");
    std::fs::write(&world_path, valid_directional_light()).unwrap();

    cmd_validate_node(&world_path, None).unwrap();
    crate::check::cmd_check(check_args(Some(world_path), project.to_path_buf())).unwrap();
    crate::check::cmd_check(check_args(Some(worlds_dir), project.to_path_buf())).unwrap();
    crate::check::cmd_check(check_args(None, project.to_path_buf())).unwrap();
}

#[cfg(not(all(feature = "build", feature = "acacia-rendering3d")))]
#[test]
fn check_rejects_directional_light_when_package_not_linked() {
    let directory = tempfile::tempdir().unwrap();
    let world_path = directory.path().join("main.acacia");
    std::fs::write(&world_path, directional_light_with_text_casts_shadows()).unwrap();

    let CliError::ValidationIssues { issues } =
        cmd_validate_node(&world_path, Some("assets/worlds/main.acacia")).unwrap_err()
    else {
        panic!("expected ValidationIssues");
    };
    let file_err = issues.join("\n");
    assert!(file_err.contains("assets/worlds/main.acacia"), "{file_err}");
    assert!(file_err.contains("Directional Light"), "{file_err}");
    assert!(file_err.contains("DirectionalLight3D"), "{file_err}");
    assert!(file_err.contains("no runtime descriptor registered"), "{file_err}");

    let CliError::ValidationIssues { issues } = crate::check::cmd_check(check_args(
        Some(directory.path().to_path_buf()),
        directory.path().to_path_buf(),
    ))
    .unwrap_err() else {
        panic!("expected ValidationIssues");
    };
    let check_err = issues.join("\n");
    assert!(check_err.contains("main.acacia"), "{check_err}");
    assert!(check_err.contains("Directional Light"), "{check_err}");
    assert!(check_err.contains("DirectionalLight3D"), "{check_err}");
}

#[cfg(all(feature = "build", feature = "acacia-core", not(feature = "acacia-physics3d")))]
#[test]
fn check_rejects_component_from_unlinked_package_with_build_enabled() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path();
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"unlinked-physics\"\n[engine.packages]\nenabled = [\"acacia-physics3d\"]\n",
    )
    .unwrap();
    let worlds_dir = project.join("assets/worlds");
    std::fs::create_dir_all(&worlds_dir).unwrap();
    let world_path = worlds_dir.join("main.acacia");
    std::fs::write(
        &world_path,
        format!(
            r#"[node_file]
id = "970d7a7d-b4bd-49b3-9eb4-e15172f8f039"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "c7c09921-4f8c-4c18-bf44-5327e97c6c87"
name = "Crate"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.Rigidbody3D]
body_type = "Dynamic"
"#
        ),
    )
    .unwrap();

    let CliError::ValidationIssues { issues } =
        crate::check::cmd_check(check_args(Some(world_path), project.to_path_buf())).unwrap_err()
    else {
        panic!("expected ValidationIssues");
    };
    let file_err = issues.join("\n");
    assert!(file_err.contains("main.acacia"), "{file_err}");
    assert!(file_err.contains("Crate"), "{file_err}");
    assert!(file_err.contains("Rigidbody3D"), "{file_err}");
    assert!(file_err.contains("no runtime descriptor registered"), "{file_err}");

    let CliError::ValidationIssues { issues } =
        crate::check::cmd_check(check_args(None, project.to_path_buf())).unwrap_err()
    else {
        panic!("expected ValidationIssues");
    };
    let project_err = issues.join("\n");
    assert!(
        project_err.contains("which are not compiled into this build tool"),
        "{project_err}"
    );
    assert!(project_err.contains("acacia-physics"), "{project_err}");
    assert!(project_err.contains("Rigidbody3D"), "{project_err}");
    assert!(project_err.contains("main.acacia"), "{project_err}");
    assert!(project_err.contains("Crate"), "{project_err}");
}

#[test]
fn check_skips_node_files_matched_by_acaciaignore_and_reports_invalid_rules() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"check-ignore\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let worlds_dir = project.join("assets/worlds");
    let raw_dir = project.join("assets/raw");
    std::fs::create_dir_all(&worlds_dir).unwrap();
    std::fs::create_dir_all(&raw_dir).unwrap();
    std::fs::write(worlds_dir.join("main.acacia"), valid_node_file()).unwrap();
    std::fs::write(raw_dir.join("broken.acacia"), "not a valid node file").unwrap();
    std::fs::write(project.join(".acaciaignore"), "assets/raw/\n").unwrap();

    crate::check::cmd_check(check_args(None, project.to_path_buf())).unwrap();

    std::fs::write(project.join(".acaciaignore"), "[z-a]\n").unwrap();
    let CliError::ValidationIssues { issues } =
        crate::check::cmd_check(check_args(None, project.to_path_buf())).unwrap_err()
    else {
        panic!("expected ValidationIssues for invalid .acaciaignore");
    };
    assert!(
        issues.iter().any(|issue| issue.contains("invalid ignore rule")),
        "{issues:?}"
    );
}

#[test]
fn check_rejects_world_referencing_ignored_instance_or_ignored_startup_world() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    std::fs::write(
        project.join("acacia.toml"),
        concat!(
            "[project]\nname = \"check-ignored-ref\"\n",
            "[engine.packages]\nenabled = []\n",
            "[build]\nstartup_world = \"assets/worlds/main.acacia\"\n",
        ),
    )
    .unwrap();
    std::fs::create_dir_all(project.join("assets/worlds")).unwrap();
    std::fs::create_dir_all(project.join("assets/raw")).unwrap();
    std::fs::write(project.join("assets/raw/prop.acacia"), valid_node_file()).unwrap();
    std::fs::write(
        project.join("assets/worlds/main.acacia"),
        format!(
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Tree"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Prop"
order = 0
dimension = "3d"
instance = "assets/raw/prop.acacia"
"#
        ),
    )
    .unwrap();
    std::fs::write(project.join(".acaciaignore"), "assets/raw/\n").unwrap();

    let CliError::ValidationIssues { issues } =
        crate::check::cmd_check(check_args(None, project.to_path_buf())).unwrap_err()
    else {
        panic!("expected ValidationIssues for ignored instance");
    };
    assert!(
        issues
            .iter()
            .any(|issue| issue.contains("assets/raw/prop.acacia") && issue.contains(".acaciaignore")),
        "{issues:?}"
    );

    std::fs::write(project.join(".acaciaignore"), "assets/worlds/main.acacia\n").unwrap();
    let CliError::ValidationIssues { issues } =
        crate::check::cmd_check(check_args(None, project.to_path_buf())).unwrap_err()
    else {
        panic!("expected ValidationIssues for ignored startup world");
    };
    assert!(
        issues
            .iter()
            .any(|issue| issue.contains("startup world") && issue.contains(".acaciaignore")),
        "{issues:?}"
    );
}
