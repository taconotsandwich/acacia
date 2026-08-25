use std::collections::HashMap;
use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};

use acacia_project::manifest::{BundleNativeLibrary, BundleSection, ProjectManifest};

use super::{
    collect_files, copy_dir_recursive, copy_optional_dir, executable_parent_payload,
    replace_bundle_dir,
};

mod macos;
#[cfg(test)]
use macos::is_macho_magic;
use macos::{build_info_plist, sign_macos_bundle};

struct ProjectBundleDeclarations {
    project_dir: PathBuf,
    manifest: ProjectManifest,
}

/// Bundle a game build into a macOS .app bundle.
pub fn bundle_macos(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    let declarations = load_project_bundle_declarations(executable)?;
    let project_dir = declarations.project_dir.as_path();
    let bundle = &declarations.manifest.bundle;
    let entitlements = declared_entitlements(project_dir, bundle)?;
    let bundle_name = format!("{}.app", app_name);

    replace_bundle_dir(output_dir, &bundle_name, |app_dir| {
        let contents = app_dir.join("Contents");
        let macos_dir = contents.join("MacOS");
        let resources = contents.join("Resources");
        let executable_destination = macos_dir.join(app_name);

        std::fs::create_dir_all(&macos_dir)?;
        std::fs::create_dir_all(&resources)?;

        std::fs::copy(executable, &executable_destination)?;
        let mut destinations = HashMap::from([(
            executable_destination.clone(),
            "bundle executable".to_string(),
        )]);
        copy_optional_dir(
            &executable_parent_payload(executable).join("data"),
            &resources.join("data"),
        )?;
        copy_optional_dir(
            &executable_parent_payload(executable).join("scripts"),
            &resources.join("scripts"),
        )?;
        stage_native_libraries(
            project_dir,
            bundle,
            "macos",
            &contents.join("Frameworks"),
            &mut destinations,
        )?;
        stage_resources(project_dir, bundle, &resources, &mut destinations)?;

        let plist = build_info_plist(app_name, &bundle.macos.info_plist)?;
        std::fs::write(contents.join("Info.plist"), plist)?;
        sign_macos_bundle(app_dir, &executable_destination, entitlements.as_deref())?;

        Ok(())
    })
}

/// Bundle a game build for Windows.
pub fn bundle_windows(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    let declarations = load_project_bundle_declarations(executable)?;
    let project_dir = declarations.project_dir.as_path();
    let bundle = &declarations.manifest.bundle;

    replace_bundle_dir(output_dir, app_name, |bundle_dir| {
        let executable_destination = bundle_dir.join(format!("{}.exe", app_name));
        std::fs::copy(executable, &executable_destination)?;
        let mut destinations =
            HashMap::from([(executable_destination, "bundle executable".to_string())]);
        copy_optional_dir(
            &executable_parent_payload(executable).join("data"),
            &bundle_dir.join("data"),
        )?;
        copy_optional_dir(
            &executable_parent_payload(executable).join("scripts"),
            &bundle_dir.join("scripts"),
        )?;
        stage_native_libraries(
            project_dir,
            bundle,
            "windows",
            bundle_dir,
            &mut destinations,
        )?;
        stage_resources(project_dir, bundle, bundle_dir, &mut destinations)
    })
}

/// Bundle a game build for Linux.
pub fn bundle_linux(
    output_dir: &Path,
    app_name: &str,
    executable: &Path,
) -> Result<(), std::io::Error> {
    let declarations = load_project_bundle_declarations(executable)?;
    let project_dir = declarations.project_dir.as_path();
    let bundle = &declarations.manifest.bundle;
    let platform = linux_platform_token(project_dir, executable);

    replace_bundle_dir(output_dir, app_name, |bundle_dir| {
        let executable_destination = bundle_dir.join(app_name);
        let script_path = bundle_dir.join("launch.sh");
        std::fs::copy(executable, &executable_destination)?;
        let mut destinations = HashMap::from([
            (executable_destination, "bundle executable".to_string()),
            (
                script_path.clone(),
                "generated Linux launch script".to_string(),
            ),
        ]);
        copy_optional_dir(
            &executable_parent_payload(executable).join("data"),
            &bundle_dir.join("data"),
        )?;
        copy_optional_dir(
            &executable_parent_payload(executable).join("scripts"),
            &bundle_dir.join("scripts"),
        )?;
        stage_native_libraries(project_dir, bundle, platform, bundle_dir, &mut destinations)?;
        stage_resources(project_dir, bundle, bundle_dir, &mut destinations)?;

        let script = format!("#!/bin/sh\ncd \"$(dirname \"$0\")\"\n./{}\n", app_name);
        std::fs::write(&script_path, script)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755))?;
            let exe_path = bundle_dir.join(app_name);
            std::fs::set_permissions(&exe_path, std::fs::Permissions::from_mode(0o755))?;
        }

        Ok(())
    })
}

fn load_project_bundle_declarations(
    executable: &Path,
) -> Result<ProjectBundleDeclarations, std::io::Error> {
    let search_root = executable.parent().unwrap_or(executable);
    for project_dir in search_root.ancestors() {
        let manifest_path = project_dir.join("acacia.toml");
        if !manifest_path.is_file() {
            continue;
        }
        let manifest = ProjectManifest::load(project_dir).map_err(|error| {
            Error::new(
                ErrorKind::InvalidData,
                format!(
                    "failed to load bundle declarations from {}: {error}",
                    manifest_path.display()
                ),
            )
        })?;
        return Ok(ProjectBundleDeclarations {
            project_dir: project_dir.to_path_buf(),
            manifest,
        });
    }
    Ok(ProjectBundleDeclarations {
        project_dir: PathBuf::new(),
        manifest: ProjectManifest::default(),
    })
}

fn stage_native_libraries(
    project_dir: &Path,
    bundle: &BundleSection,
    platform: &str,
    destination_dir: &Path,
    destinations: &mut HashMap<PathBuf, String>,
) -> Result<(), std::io::Error> {
    let mut destination_created = false;
    for library in &bundle.native_libraries {
        if !native_library_applies(library, platform) {
            continue;
        }
        let source = declared_source_path(project_dir, "native library", &library.source)?;
        let metadata = declared_source_metadata("native library", &library.source, &source)?;
        if !metadata.is_file() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!(
                    "bundle native library source '{}' is not a file",
                    library.source
                ),
            ));
        }
        let file_name = portable_bundle_path(&library.source)
            .file_name()
            .map(|name| name.to_owned())
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::InvalidInput,
                    format!(
                        "bundle native library source '{}' has no file name",
                        library.source
                    ),
                )
            })?;
        if !destination_created {
            std::fs::create_dir_all(destination_dir)?;
            destination_created = true;
        }
        let destination = destination_dir.join(file_name);
        reserve_destination(
            destinations,
            &destination,
            &format!("bundle native library source '{}'", library.source),
        )?;
        std::fs::copy(&source, destination)?;
    }
    Ok(())
}

fn native_library_applies(library: &BundleNativeLibrary, platform: &str) -> bool {
    library.platforms.is_empty()
        || library.platforms.iter().any(|declared| {
            declared == platform || (is_linux_platform(platform) && declared == "linux")
        })
}

fn is_linux_platform(platform: &str) -> bool {
    matches!(platform, "linux" | "steamos" | "fedora" | "ubuntu")
}

fn linux_platform_token(project_dir: &Path, executable: &Path) -> &'static str {
    let build_dir = project_dir.join("build");
    let target_dir = executable
        .strip_prefix(build_dir)
        .ok()
        .and_then(|relative| relative.components().next())
        .and_then(|component| component.as_os_str().to_str());
    match target_dir {
        Some("steamos") => "steamos",
        Some("fedora") => "fedora",
        Some("ubuntu") => "ubuntu",
        _ => "linux",
    }
}

fn stage_resources(
    project_dir: &Path,
    bundle: &BundleSection,
    resources_dir: &Path,
    destinations: &mut HashMap<PathBuf, String>,
) -> Result<(), std::io::Error> {
    for resource in &bundle.resources {
        let source = declared_source_path(project_dir, "resource", &resource.source)?;
        let metadata = declared_source_metadata("resource", &resource.source, &source)?;
        let destination = match resource.destination.as_deref() {
            Some(destination) => portable_bundle_path(destination),
            None => portable_bundle_path(&resource.source)
                .file_name()
                .map(PathBuf::from)
                .ok_or_else(|| {
                    Error::new(
                        ErrorKind::InvalidInput,
                        format!(
                            "bundle resource source '{}' has no file name",
                            resource.source
                        ),
                    )
                })?,
        };
        let destination = resources_dir.join(destination);
        let owner = format!("bundle resource source '{}'", resource.source);
        if metadata.is_dir() {
            reject_reserved_destination(destinations, &destination, &owner)?;
            for source_file in collect_files(&source)? {
                let relative = source_file.strip_prefix(&source).map_err(|error| {
                    Error::other(format!(
                        "failed to map bundle resource source '{}': {error}",
                        resource.source
                    ))
                })?;
                reserve_destination(destinations, &destination.join(relative), &owner)?;
            }
            copy_dir_recursive(&source, &destination)?;
        } else if metadata.is_file() {
            reserve_destination(destinations, &destination, &owner)?;
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&source, &destination)?;
        } else {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!(
                    "bundle resource source '{}' is neither a file nor a directory",
                    resource.source
                ),
            ));
        }
    }
    Ok(())
}

fn declared_entitlements(
    project_dir: &Path,
    bundle: &BundleSection,
) -> Result<Option<PathBuf>, std::io::Error> {
    let Some(source) = bundle.macos.entitlements.as_deref() else {
        return Ok(None);
    };
    let path = declared_source_path(project_dir, "macOS entitlements", source)?;
    let metadata = declared_source_metadata("macOS entitlements", source, &path)?;
    if !metadata.is_file() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!("bundle macOS entitlements source '{source}' is not a file"),
        ));
    }
    Ok(Some(path))
}

fn declared_source_path(
    project_dir: &Path,
    declaration: &str,
    source: &str,
) -> Result<PathBuf, std::io::Error> {
    let portable = source.replace('\\', "/");
    let path = Path::new(&portable);
    let has_windows_prefix = portable
        .as_bytes()
        .get(..2)
        .is_some_and(|prefix| prefix[0].is_ascii_alphabetic() && prefix[1] == b':');
    let mut depth = 0usize;
    let mut invalid = source.is_empty() || path.is_absolute() || has_windows_prefix;
    for component in path.components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth == 0 => invalid = true,
            Component::ParentDir => depth -= 1,
            Component::RootDir | Component::Prefix(_) => invalid = true,
        }
    }
    if invalid {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!(
                "bundle {declaration} source must be project-relative and stay inside the project root: '{source}'"
            ),
        ));
    }
    Ok(project_dir.join(path))
}

fn reserve_destination(
    destinations: &mut HashMap<PathBuf, String>,
    destination: &Path,
    owner: &str,
) -> Result<(), std::io::Error> {
    reject_reserved_destination(destinations, destination, owner)?;
    destinations.insert(destination.to_path_buf(), owner.to_string());
    Ok(())
}

fn reject_reserved_destination(
    destinations: &HashMap<PathBuf, String>,
    destination: &Path,
    owner: &str,
) -> Result<(), std::io::Error> {
    let Some(existing) = destinations.get(destination) else {
        return Ok(());
    };
    Err(Error::new(
        ErrorKind::InvalidInput,
        format!(
            "{owner} stages to '{}' which is already used by {existing}",
            destination.display()
        ),
    ))
}

fn declared_source_metadata(
    declaration: &str,
    source: &str,
    path: &Path,
) -> Result<std::fs::Metadata, std::io::Error> {
    std::fs::metadata(path).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Error::new(
                ErrorKind::NotFound,
                format!("bundle {declaration} source does not exist: '{source}'"),
            )
        } else {
            Error::new(
                error.kind(),
                format!("failed to inspect bundle {declaration} source '{source}': {error}"),
            )
        }
    })
}

fn portable_bundle_path(path: &str) -> PathBuf {
    PathBuf::from(path.replace('\\', "/"))
}

#[cfg(test)]
#[path = "../tests/bundle/desktop/mod.rs"]
mod tests;
