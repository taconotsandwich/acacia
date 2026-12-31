#[cfg(feature = "scripting")]
use super::*;
#[cfg(feature = "scripting")]
use acacia_asset::RuntimeRole;

/// A C#-scripting project, with an entry csproj when `csproj` is set.
#[cfg(feature = "scripting")]
fn csharp_project(project_dir: &std::path::Path, csproj: bool) -> BuildContext {
    std::fs::write(
        project_dir.join("sdk-pin.acaprj"),
        r#"
[project]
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
        std::fs::write(scripts_dir.join("SdkPin.csproj"), r#"<Project Sdk="Acacia.Sdk" />"#).unwrap();
    }
    BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap()
}

#[cfg(feature = "scripting")]
#[test]
fn cli_build_writes_the_sdk_pin_before_dotnet_runs() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = csharp_project(dir.path(), true);

    let csproj = entry_csproj_for_build(&ctx).unwrap();

    assert!(csproj.is_some_and(|path| path.ends_with("SdkPin.csproj")));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("global.json")).unwrap(),
        acacia_project::scaffold::pinned_project_global_json()
    );
}

#[cfg(feature = "scripting")]
#[test]
fn the_entry_csproj_is_named_as_the_project_directory_is() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = csharp_project(dir.path(), true);

    assert_eq!(
        entry_csproj_for_build(&ctx).unwrap(),
        Some(ctx.asset_dir.join("scripts/csharp/SdkPin.csproj"))
    );
}

#[cfg(feature = "scripting")]
#[test]
fn cli_build_without_a_csharp_project_writes_no_sdk_pin() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = csharp_project(dir.path(), false);

    assert!(entry_csproj_for_build(&ctx).unwrap().is_none());
    assert!(!dir.path().join("global.json").exists());
}
