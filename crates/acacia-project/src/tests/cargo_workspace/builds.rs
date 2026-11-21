use std::{path::Path, process::Command};

use crate::{
    cargo_workspace,
    scaffold::{PackageScaffoldOptions, create_project_with_packages},
};

#[test]
fn new_project_sample_fixture_and_plugin_build_with_owned_profiles() {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let new = temporary.path().join("new-project");
    create_project_with_packages(
        &new,
        "profile-project",
        PackageScaffoldOptions {
            engine_packages: vec!["acacia-script-cs".into()],
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        new.join("assets/scripts/csharp").is_dir(),
        "the new project includes C# scripts"
    );
    for (name, original) in [
        ("new", new.join("Cargo.toml")),
        ("sample", engine.join("samples/sample-core/Cargo.toml")),
        (
            "fixture",
            engine.join("crates/acacia-acceptance/tests/fixtures/managed_runtime/Cargo.toml"),
        ),
        (
            "plugin",
            engine.join("samples/sample-rust-minimal/Cargo.toml"),
        ),
    ] {
        let project = temporary.path().join(name);
        std::fs::create_dir_all(project.join("plugin/src")).unwrap();
        let mut manifest: toml::Table =
            toml::from_str(&std::fs::read_to_string(original).unwrap()).unwrap();
        manifest
            .get_mut("workspace")
            .unwrap()
            .as_table_mut()
            .unwrap()
            .insert("members".into(), vec![toml::Value::from("plugin")].into());
        std::fs::write(
            project.join("Cargo.toml"),
            toml::to_string(&manifest).unwrap(),
        )
        .unwrap();
        let dependency = temporary.path().join(format!("{name}-dependency"));
        std::fs::create_dir_all(dependency.join("src")).unwrap();
        std::fs::write(dependency.join("Cargo.toml"), "[package]\nname = 'profile-dependency'\nversion = '0.0.0'\nedition = '2021'\n[workspace]\n").unwrap();
        std::fs::write(
            dependency.join("src/lib.rs"),
            "pub fn value() -> u32 { 42 }\n",
        )
        .unwrap();
        std::fs::write(project.join("plugin/Cargo.toml"), format!("[package]\nname = 'profile-probe'\nversion = '0.0.0'\nedition = '2021'\n[lib]\ncrate-type = ['rlib', 'cdylib']\n[dependencies]\nprofile-dependency = {{ path = {:?} }}\n", dependency)).unwrap();
        std::fs::write(project.join("plugin/src/lib.rs"), "pub fn value() -> u32 { profile_dependency::value() }\n#[test] fn works() { assert_eq!(value(), 42); }\n").unwrap();
        // Cargo applies cross-crate LTO when linking the final image.
        std::fs::write(
            project.join("plugin/src/main.rs"),
            "fn main() { assert_eq!(profile_probe::value(), 42); }\n",
        )
        .unwrap();
        for (profile, workspace_opt, dependency_opt) in
            [("dev", "0", "0"), ("test", "1", "2"), ("release", "3", "3")]
        {
            let mut cargo =
                Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
            cargo.args(if profile == "test" {
                vec!["test", "--no-run"]
            } else {
                vec!["build"]
            });
            cargo
                .args(["--offline", "--profile", profile, "--manifest-path"])
                .arg(project.join("plugin/Cargo.toml"))
                .args(["--message-format=json", "-vv", "--target-dir"])
                .arg(project.join("target"))
                .current_dir(&project);
            let output = cargo.output().unwrap();
            assert!(
                output.status.success(),
                "{name}/{profile}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            for (package, expected) in [
                ("profile_probe", workspace_opt),
                ("profile_dependency", dependency_opt),
            ] {
                let artifacts: Vec<serde_json::Value> = String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .filter_map(|line| serde_json::from_str(line).ok())
                    .collect();
                let artifact = artifacts
                    .iter()
                    .find(|message| {
                        message["reason"] == "compiler-artifact"
                            && message["target"]["name"] == package
                    })
                    .expect("Cargo emitted the compiled package");
                assert_eq!(
                    artifact["profile"]["opt_level"], expected,
                    "{name}/{profile}/{package}"
                );
            }
            if profile == "release" {
                let arguments = String::from_utf8_lossy(&output.stderr);
                for flag in ["lto=thin", "codegen-units=1", "strip=symbols"] {
                    assert!(
                        arguments.contains(flag),
                        "{name} release missing {flag}: {arguments}"
                    );
                }
            }
        }
        let mut custom = cargo_workspace::load(&project).unwrap();
        custom["profile"]["dev"]["opt-level"] = 2.into();
        std::fs::write(
            project.join("Cargo.toml"),
            toml::to_string(&custom).unwrap(),
        )
        .unwrap();
        assert_eq!(
            cargo_workspace::profile_value(&project, "dev", "opt-level").unwrap(),
            Some(2.into())
        );
    }
}
