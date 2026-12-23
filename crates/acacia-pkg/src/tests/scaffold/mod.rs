use super::*;
use crate::csharp::resolve_package_script_projects;
use crate::manifest::PackageManifest;

const GLOBAL_JSON: &str = "{ \"sdk\": { \"version\": \"10.0.100\" } }\n";

#[test]
fn a_new_package_has_its_manifest_folders_csharp_project_and_repository() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("pixel-fx");
    create_package(&dir, "pixel-fx", GLOBAL_JSON).unwrap();

    let manifest = PackageManifest::load(&dir).unwrap();
    assert_eq!(manifest.package.name, "pixel-fx");
    assert!(dir.join("assets").is_dir());
    assert!(dir.join("node_assets").is_dir());
    let csproj = std::fs::read_to_string(dir.join("dotnet/PixelFx/PixelFx.csproj")).unwrap();
    assert!(csproj.starts_with("<Project Sdk=\"Acacia.Sdk\">"), "{csproj}");
    assert!(csproj.contains("<AssemblyName>PixelFx</AssemblyName>"), "{csproj}");
    std::fs::write(dir.join("dotnet/PixelFx/Glow.cs"), "class Glow {}").unwrap();
    let projects = resolve_package_script_projects(&[(manifest.package.name.clone(), dir.clone())]).unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(
        projects[0].project_path,
        dir.join("dotnet/PixelFx/PixelFx.csproj").canonicalize().unwrap()
    );
    assert_eq!(projects[0].script_count, 1);
    assert_eq!(std::fs::read_to_string(dir.join("global.json")).unwrap(), GLOBAL_JSON);
    assert_eq!(std::fs::read_to_string(dir.join(".gitignore")).unwrap(), "bin/\nobj/\n");
    assert!(dir.join(".git").is_dir(), "a package gets a repository of its own");
}

#[test]
fn a_name_that_is_no_plain_package_name_makes_nothing() {
    let parent = tempfile::tempdir().unwrap();
    for name in [
        "../escape",
        "nested/name",
        "bad package",
        "",
        " padded",
        ".",
        "..",
        ".hidden",
        "NUL",
    ] {
        let error = create_package(&parent.path().join("pkg"), name, GLOBAL_JSON).unwrap_err();
        assert!(
            matches!(&error, PkgError::InvalidPackageName { name: refused, .. } if refused == name),
            "{name:?}: {error}"
        );
    }
    assert!(std::fs::read_dir(parent.path()).unwrap().next().is_none());
}

#[test]
fn an_existing_folder_is_refused_and_left_as_it_is() {
    let parent = tempfile::tempdir().unwrap();
    let dir = parent.path().join("taken");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("notes.txt"), "mine").unwrap();

    let error = create_package(&dir, "taken", GLOBAL_JSON).unwrap_err();
    assert!(
        matches!(&error, PkgError::DirectoryExists { path } if *path == dir),
        "{error}"
    );
    let entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, ["notes.txt"]);
}
