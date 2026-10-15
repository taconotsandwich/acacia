//! Materializing a project's `[bundle]` declarations into a destination
//! directory.
//!
//! Both the packaged desktop bundle and an editor-play session have to put the
//! same declared files somewhere the running process can find them, and they
//! must agree on what "somewhere" contains. Keeping the copy logic next to the
//! declarations it reads is what stops the two from drifting into subtly
//! different notions of which library applies to which platform.

use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};

use crate::manifest::{BundleNativeLibrary, BundleResource, BundleSection};

mod destinations;
mod sources;
pub use destinations::{reserve_destination, reserve_directory, reserve_tree, StagedDestinations};

/// Copy every declared native library that applies to `platform` into
/// `destination_dir`, flat, under its own file name.
pub fn stage_native_libraries(
    project_dir: &Path,
    bundle: &BundleSection,
    platform: &str,
    destination_dir: &Path,
    destinations: &mut StagedDestinations,
) -> Result<Vec<PathBuf>, Error> {
    let mut destination_created = false;
    let mut staged = Vec::new();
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
        destinations.validate_relative_destination(Path::new(&file_name))?;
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
        std::fs::copy(&source, &destination)?;
        staged.push(destination);
    }
    Ok(staged)
}

/// Copy every declared resource that applies to `platform` into
/// `resources_dir` at its declared destination, preserving directory trees
/// intact.
pub fn stage_resources(
    project_dir: &Path,
    bundle: &BundleSection,
    platform: &str,
    resources_dir: &Path,
    destinations: &mut StagedDestinations,
) -> Result<Vec<PathBuf>, Error> {
    let mut staged = Vec::new();
    for resource in &bundle.resources {
        if !resource_applies(resource, platform) {
            continue;
        }
        let source = declared_source_path(project_dir, "resource", &resource.source)?;
        let metadata = declared_source_metadata("resource", &resource.source, &source)?;
        let destination = match resource.destination.as_deref() {
            Some(destination) => validate_resource_destination(destination)?,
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
        destinations.validate_relative_destination(&destination)?;
        let destination = resources_dir.join(destination);
        let owner = format!("bundle resource source '{}'", resource.source);
        if metadata.is_dir() {
            let entries = sources::resource_tree(project_dir, &source)?;
            for entry in &entries {
                destinations.validate_relative_destination(&entry.relative)?;
                let path = destination.join(&entry.relative);
                if entry.directory {
                    reserve_directory(destinations, &path, &owner)?;
                } else {
                    reserve_destination(destinations, &path, &owner)?;
                }
            }
            for entry in entries {
                let path = destination.join(entry.relative);
                if entry.directory {
                    std::fs::create_dir_all(path)?;
                } else {
                    std::fs::copy(entry.source, path)?;
                }
            }
            staged.push(destination);
        } else if metadata.is_file() {
            reserve_destination(destinations, &destination, &owner)?;
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&source, &destination)?;
            staged.push(destination);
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
    Ok(staged)
}

/// Mirror the declarations a packaged bundle would stage into `payload_dir`,
/// the flat directory an editor-play session resolves its native library and
/// resource paths against.
///
/// The payload is rebuilt from scratch every time. A declaration dropped from
/// the manifest has to disappear from the payload too, and re-copying a handful
/// of files once per play session is cheaper than tracking which of them
/// changed since the last one.
pub fn stage_editor_play_native_payload(
    project_dir: &Path,
    bundle: &BundleSection,
    platform: &str,
    payload_dir: &Path,
) -> Result<(), Error> {
    match std::fs::remove_dir_all(payload_dir) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut destinations = StagedDestinations::new(platform);
    stage_native_libraries(
        project_dir,
        bundle,
        platform,
        payload_dir,
        &mut destinations,
    )?;
    stage_resources(
        project_dir,
        bundle,
        platform,
        payload_dir,
        &mut destinations,
    )
    .map(|_| ())
}

/// The platform token a declaration must name to apply to the host this build
/// runs on.
pub const fn host_platform_token() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

/// Whether `library` is declared for `platform`. An empty platform list means
/// every platform.
pub fn native_library_applies(library: &BundleNativeLibrary, platform: &str) -> bool {
    platform_list_applies(&library.platforms, platform)
}

/// Whether `resource` is declared for `platform`. An empty platform list
/// means every platform.
pub fn resource_applies(resource: &BundleResource, platform: &str) -> bool {
    platform_list_applies(&resource.platforms, platform)
}

fn platform_list_applies(platforms: &[String], platform: &str) -> bool {
    platforms.is_empty()
        || platforms.iter().any(|declared| {
            declared == platform || (is_linux_platform(platform) && declared == "linux")
        })
}

/// Whether `platform` is one of the Linux distribution tokens, all of which a
/// `linux` declaration also covers.
pub fn is_linux_platform(platform: &str) -> bool {
    matches!(platform, "linux" | "steamos" | "fedora" | "ubuntu")
}

/// Resolve a declared source against `project_dir`, rejecting anything that is
/// absolute or escapes the project root.
pub fn declared_source_path(
    project_dir: &Path,
    declaration: &str,
    source: &str,
) -> Result<PathBuf, Error> {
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
    sources::contained_source(project_dir, &project_dir.join(path)).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Error::new(
                ErrorKind::NotFound,
                format!("bundle {declaration} source does not exist: '{source}'"),
            )
        } else {
            error
        }
    })
}

/// Inspect a declared source, reporting a missing file by the name the project
/// declared rather than by its resolved path.
pub fn declared_source_metadata(
    declaration: &str,
    source: &str,
    path: &Path,
) -> Result<std::fs::Metadata, Error> {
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

/// Interpret a declared path with either separator as a portable path.
pub fn portable_bundle_path(path: &str) -> PathBuf {
    PathBuf::from(path.replace('\\', "/"))
}

pub(crate) fn validate_resource_destination(value: &str) -> Result<PathBuf, Error> {
    let path = portable_bundle_path(value);
    if value.is_empty()
        || value.contains(':')
        || path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
        || !path
            .components()
            .any(|part| matches!(part, Component::Normal(_)))
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!(
                "bundle resource destination must be relative without parent components: '{value}'"
            ),
        ));
    }
    Ok(path)
}

#[cfg(test)]
#[path = "tests/bundle_staging/mod.rs"]
mod tests;
