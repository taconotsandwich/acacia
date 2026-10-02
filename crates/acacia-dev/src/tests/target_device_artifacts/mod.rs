use std::{
    collections::BTreeSet,
    path::{Component, Path, PathBuf},
};

use super::*;

fn operands(name: &str) -> Vec<String> {
    vec![
        name.to_owned(),
        ACCEPTANCE_ACACIA_CLI.to_owned(),
        IMPORT_FIXTURE_WORKER.to_owned(),
    ]
}

#[test]
fn probe_operands_name_one_probe_and_the_staged_cli_and_worker() {
    assert_eq!(
        parse_probe_operands(&operands("android")),
        Ok(TargetRuntimeProbe::Android)
    );
    assert_eq!(
        parse_probe_operands(&operands("ios")),
        Ok(TargetRuntimeProbe::Ios)
    );
    let mut extra = operands("ios");
    extra.push("extra".to_owned());
    for rejected in [
        operands("ios-simulator"),
        operands("windows"),
        vec!["ios".to_owned()],
        vec![
            "ios".to_owned(),
            IMPORT_FIXTURE_WORKER.to_owned(),
            ACCEPTANCE_ACACIA_CLI.to_owned(),
        ],
        extra,
    ] {
        let error = parse_probe_operands(&rejected).unwrap_err();
        assert!(error.contains("<android|ios>"), "{error}");
    }
}

#[test]
fn runner_command_rejects_positional_arguments() {
    let error = stage_target_device_runner(vec!["extra".to_owned()]).unwrap_err();
    assert!(error.contains("accepts no arguments"), "{error}");
}

#[test]
fn probe_fixture_files_are_the_whole_fixture() {
    let root = crate::workspace_root().unwrap();
    let prefix = format!("{PROBE_FIXTURE}/");
    let files = crate::git_source_files::enumerate(
        &root,
        ["--", PROBE_FIXTURE],
        "list the target-runtime probe fixture",
        "git returned a non-UTF-8 fixture path",
        |command| command.output(),
        |relative| relative.strip_prefix(&prefix).map(str::to_owned),
    )
    .unwrap();
    assert_eq!(
        files,
        PROBE_FIXTURE_FILES
            .into_iter()
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
    );
}

#[test]
fn copied_manifest_resolves_the_fixture_path_dependencies() {
    let root = crate::workspace_root().unwrap();
    let fixture = root.join(PROBE_FIXTURE);
    let manifest = fs::read_to_string(fixture.join(PROBE_MANIFEST)).unwrap();
    let relocated = relocate_path_dependencies(&manifest).unwrap();
    let original = dependency_paths(&manifest, &fixture.join(PROBE_MANIFEST));
    assert_eq!(original.len(), 3, "{original:?}");
    for probe in TargetRuntimeProbe::ALL {
        let copy = root
            .join(TARGET_RUNTIME_ROOT)
            .join(probe.name())
            .join(PROJECT_DIRECTORY);
        assert_eq!(
            dependency_paths(&relocated, &copy.join(PROBE_MANIFEST)),
            original,
            "{}",
            probe.name()
        );
    }
    for dependency in &original {
        assert!(dependency.join("Cargo.toml").is_file(), "{dependency:?}");
    }

    assert!(relocate_path_dependencies("[dependencies]\nserde = \"1\"\n").is_err());
    assert!(relocate_path_dependencies(
        "[dependencies]\na = { path = \"../../../../../a\" }\nb = { path = \"../b\" }\n"
    )
    .is_err());
}

fn dependency_paths(manifest: &str, manifest_path: &Path) -> Vec<PathBuf> {
    let document = toml::from_str::<toml::Value>(manifest).unwrap();
    let directory = manifest_path.parent().unwrap();
    document["dependencies"]
        .as_table()
        .unwrap()
        .values()
        .filter_map(|dependency| dependency.get("path").and_then(toml::Value::as_str))
        .map(|path| lexical(&directory.join(path)))
        .collect()
}

fn lexical(path: &Path) -> PathBuf {
    let mut resolved = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => assert!(resolved.pop(), "{path:?} climbs past its root"),
            Component::CurDir => {}
            other => resolved.push(other),
        }
    }
    resolved
}

#[test]
fn probe_build_result_must_be_the_probe_bundle_for_the_target() {
    let result = |target: &str, bundle_id: &str| {
        format!(
            "{{\"Ok\":{{\"target\":\"{target}\",\"artifact\":\"/project/builds/probe.app\",\
             \"executable\":null,\"bundle_id\":\"{bundle_id}\"}}}}\n"
        )
    };
    assert_eq!(
        probe_artifact(
            result("ios-simulator", PROBE_BUNDLE_ID).as_bytes(),
            "ios-simulator"
        ),
        Ok(PathBuf::from("/project/builds/probe.app"))
    );
    for (stdout, expected) in [
        (result("android", PROBE_BUNDLE_ID), "reported target"),
        (result("ios-simulator", "com.example.other"), "bundle ID"),
        (
            "{\"Err\":{\"kind\":\"Setup\",\"message\":\"no simulator SDK\"}}\n".to_owned(),
            "no simulator SDK",
        ),
        (
            format!(
                "Compiling probe\n{}",
                result("ios-simulator", PROBE_BUNDLE_ID)
            ),
            "one JSON result",
        ),
        (String::new(), "one JSON result"),
    ] {
        let error = probe_artifact(stdout.as_bytes(), "ios-simulator").unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn probe_outputs_are_the_files_the_runner_reads() {
    for probe in TargetRuntimeProbe::ALL {
        let output = Path::new(TARGET_RUNTIME_ROOT).join(probe.name());
        for artifact in [probe.package(), probe.executable()] {
            assert_eq!(Path::new(artifact).parent(), Some(output.as_path()));
        }
    }
    // The runner reads the iOS executable by name inside the app bundle, which
    // names it after the project.
    let fixture = crate::workspace_root().unwrap().join(PROBE_FIXTURE);
    let project =
        toml::from_str::<toml::Value>(&fs::read_to_string(fixture.join("acacia.toml")).unwrap())
            .unwrap();
    assert_eq!(
        project["project"]["name"].as_str(),
        Some(file_name(TargetRuntimeProbe::Ios.executable()))
    );
    assert_eq!(
        file_name(TargetRuntimeProbe::Android.executable()),
        "libacacia_runtime.so"
    );
}
