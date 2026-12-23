//! A new package on disk: its manifest, the folders its exports name, the C#
//! project its scripts build in, and a git repository of its own.

use std::path::Path;
use std::process::Command;

use crate::control::PackageControl;
use crate::csharp::package_assembly_name;
use crate::error::PkgError;
use crate::manifest::require_package_name;

/// Make the package `name` in the folder `dir`, which must not exist yet:
/// `package.toml`, `assets/`, `node_assets/`, the C# project
/// `dotnet/<Assembly>/<Assembly>.csproj`, `global.json`, a `.gitignore` and,
/// when `git` runs, a repository.
///
/// `name` must pass `validate_package_name` (`PkgError::InvalidPackageName`).
/// It is checked on its own and never read from `dir`, so a caller that joins
/// it to a folder is never led out of that folder. A `dir` that exists is
/// refused (`PkgError::DirectoryExists`) and left as it is. `global_json` pins
/// the .NET SDK and `Acacia.Sdk` the C# project builds with. Those versions
/// belong to the project model in `acacia-project`, so the caller passes
/// them in.
pub fn create_package(dir: &Path, name: &str, global_json: &str) -> Result<(), PkgError> {
    require_package_name(name)?;
    if dir.exists() {
        return Err(PkgError::DirectoryExists {
            path: dir.to_path_buf(),
        });
    }

    let assembly = package_assembly_name(name);
    let project = dir.join("dotnet").join(&assembly);
    std::fs::create_dir_all(dir.join("assets"))?;
    std::fs::create_dir_all(dir.join("node_assets"))?;
    std::fs::create_dir_all(&project)?;
    std::fs::write(
        dir.join("package.toml"),
        format!(
            r#"[package]
name = "{name}"
version = "0.1.0"
description = ""
authors = []
license = ""

[engine]
acacia = ">=0.1.0"

[exports]
assets = ["assets/**"]
worlds = ["node_assets/**/*.acacia"]
scripts = ["dotnet/{assembly}/**/*.cs"]
"#
        ),
    )?;
    std::fs::write(
        project.join(format!("{assembly}.csproj")),
        format!(
            r#"<Project Sdk="Acacia.Sdk">
  <PropertyGroup>
    <AssemblyName>{assembly}</AssemblyName>
    <RootNamespace>{assembly}</RootNamespace>
  </PropertyGroup>
</Project>
"#
        ),
    )?;
    std::fs::write(dir.join("global.json"), global_json)?;
    std::fs::write(dir.join(".gitignore"), "bin/\nobj/\n")?;
    init_repository(dir);
    Ok(())
}

/// Give the package in `dir` a repository of its own. An inherited
/// `GIT_DIR`, `GIT_WORK_TREE` or `GIT_INDEX_FILE` would reinitialize another
/// one instead, so they are cleared. A package works without a repository, so
/// a `git` that is missing or fails leaves it without one.
fn init_repository(dir: &Path) {
    let mut git = Command::new("git");
    git.arg("init")
        .arg(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE");
    let _ = PackageControl::default().run(&mut git, "initialize the package repository");
}

#[cfg(test)]
#[path = "tests/scaffold/mod.rs"]
mod tests;
