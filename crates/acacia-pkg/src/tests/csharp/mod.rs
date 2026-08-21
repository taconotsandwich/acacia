use super::*;

#[test]
fn assembly_name_conversions() {
    assert_eq!(package_assembly_name("pixel-fx"), "PixelFx");
    assert_eq!(package_assembly_name("ui-toolkit"), "UiToolkit");
    assert_eq!(package_assembly_name("simple"), "Simple");
    assert_eq!(package_assembly_name("my_cool_package"), "MyCoolPackage");
    assert_eq!(package_assembly_name("a-b-c"), "ABC");
}

#[test]
fn collect_scripts_finds_cs_files() {
    let dir = tempfile::tempdir().unwrap();
    let pkg_dir = dir.path();

    std::fs::create_dir_all(pkg_dir.join("dotnet/PixelFx")).unwrap();
    std::fs::write(pkg_dir.join("dotnet/PixelFx/Effect.cs"), "class Effect {}").unwrap();
    std::fs::write(pkg_dir.join("dotnet/PixelFx/Bloom.cs"), "class Bloom {}").unwrap();
    std::fs::write(pkg_dir.join("dotnet/PixelFx/notes.txt"), "not a script").unwrap();

    let scripts =
        collect_package_scripts(pkg_dir, &["dotnet/PixelFx/**/*.cs".to_string()]).unwrap();

    assert_eq!(scripts.len(), 2);
    assert!(scripts.iter().all(|p| p.extension().unwrap() == "cs"));
}

#[test]
fn no_scripts_returns_empty() {
    let dir = tempfile::tempdir().unwrap();
    let scripts =
        collect_package_scripts(dir.path(), &["dotnet/Nothing/**/*.cs".to_string()]).unwrap();
    assert!(scripts.is_empty());
}

#[test]
fn invalid_glob_returns_error() {
    let dir = tempfile::tempdir().unwrap();
    let result = collect_package_scripts(dir.path(), &["dotnet/[/**/*.cs".to_string()]);
    assert!(matches!(result, Err(PkgError::InvalidScriptExport { .. })));
}

#[test]
fn non_csharp_match_returns_error() {
    let dir = tempfile::tempdir().unwrap();
    let pkg_dir = dir.path();
    std::fs::create_dir_all(pkg_dir.join("dotnet/PixelFx")).unwrap();
    std::fs::write(pkg_dir.join("dotnet/PixelFx/notes.txt"), "not a script").unwrap();

    let result = collect_package_scripts(pkg_dir, &["dotnet/PixelFx/*".to_string()]);
    assert!(matches!(result, Err(PkgError::InvalidScriptExport { .. })));
}

#[test]
fn resolves_script_exports_to_the_package_project() {
    let dir = tempfile::tempdir().unwrap();
    let package_dir = dir.path().join("pixel-fx");
    std::fs::create_dir_all(package_dir.join("dotnet/PixelFx")).unwrap();
    std::fs::write(
        package_dir.join("package.toml"),
        r#"
[package]
name = "pixel-fx"
version = "0.1.0"

[exports]
scripts = ["dotnet/PixelFx/**/*.cs"]
"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("dotnet/PixelFx/Effect.cs"),
        "public sealed class Effect {}",
    )
    .unwrap();
    let project = package_dir.join("dotnet/PixelFx/PixelFx.csproj");
    std::fs::write(&project, "<Project Sdk=\"Microsoft.NET.Sdk\" />").unwrap();

    let projects =
        resolve_package_script_projects(&[("pixel-fx".to_string(), package_dir)]).unwrap();

    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].package_name, "pixel-fx");
    assert_eq!(projects[0].project_path, project.canonicalize().unwrap());
    assert_eq!(projects[0].script_count, 1);
}
