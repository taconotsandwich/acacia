use super::*;

/// A C#-scripting project, with an entry csproj when `csproj` is set.
fn csharp_project(project_dir: &std::path::Path, csproj: bool) -> BuildContext {
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"
[project]
name = "sdk-pin"
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-script-cs"]
"#,
    )
    .unwrap();
    let scripts_dir = project_dir.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts_dir).unwrap();
    if csproj {
        std::fs::write(
            scripts_dir.join("SdkPin.csproj"),
            r#"<Project Sdk="Microsoft.NET.Sdk" />"#,
        )
        .unwrap();
    }
    BuildContext::new(project_dir, BuildProfile::Dev, TargetPlatform::Linux).unwrap()
}

#[test]
fn cli_build_moves_an_older_engine_sdk_pin_before_dotnet_runs() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = csharp_project(dir.path(), true);
    let global_json = dir.path().join("global.json");
    std::fs::write(
        &global_json,
        r#"{"sdk":{"version":"10.0.400","rollForward":"disable","allowPrerelease":false}}"#,
    )
    .unwrap();

    let csproj = entry_csproj_for_build(&ctx).unwrap();

    assert!(csproj.is_some_and(|path| path.ends_with("SdkPin.csproj")));
    assert_eq!(
        std::fs::read_to_string(&global_json).unwrap(),
        acacia_scripting_build::pinned_global_json()
    );
}

#[test]
fn cli_build_without_a_csharp_project_writes_no_sdk_pin() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = csharp_project(dir.path(), false);

    assert!(entry_csproj_for_build(&ctx).unwrap().is_none());
    assert!(!dir.path().join("global.json").exists());
}
