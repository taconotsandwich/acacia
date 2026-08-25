//! Materializing a project's `[bundle]` declarations into a destination
//! directory.
//!
//! Both the packaged desktop bundle and an editor-play session have to put the
//! same declared files somewhere the running process can find them, and they
//! must agree on what "somewhere" contains. Keeping the copy logic next to the
//! declarations it reads is what stops the two from drifting into subtly
//! different notions of which library applies to which platform.

use std::collections::HashMap;
use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};

use crate::manifest::{BundleNativeLibrary, BundleSection};

/// Destinations already claimed during one staging pass, mapped to the
/// declaration that claimed them, so a second declaration writing to the same
/// path is reported instead of silently overwriting the first.
pub type StagedDestinations = HashMap<PathBuf, String>;

/// Copy every declared native library that applies to `platform` into
/// `destination_dir`, flat, under its own file name.
pub fn stage_native_libraries(
    project_dir: &Path,
    bundle: &BundleSection,
    platform: &str,
    destination_dir: &Path,
    destinations: &mut StagedDestinations,
) -> Result<(), Error> {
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

/// Copy every declared resource into `resources_dir` at its declared
/// destination, preserving directory trees intact.
pub fn stage_resources(
    project_dir: &Path,
    bundle: &BundleSection,
    resources_dir: &Path,
    destinations: &mut StagedDestinations,
) -> Result<(), Error> {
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
    let mut destinations = StagedDestinations::new();
    stage_native_libraries(
        project_dir,
        bundle,
        platform,
        payload_dir,
        &mut destinations,
    )?;
    stage_resources(project_dir, bundle, payload_dir, &mut destinations)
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
    library.platforms.is_empty()
        || library.platforms.iter().any(|declared| {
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
    Ok(project_dir.join(path))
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

/// Claim `destination` for `owner`, failing if another declaration already
/// claimed it.
pub fn reserve_destination(
    destinations: &mut StagedDestinations,
    destination: &Path,
    owner: &str,
) -> Result<(), Error> {
    reject_reserved_destination(destinations, destination, owner)?;
    destinations.insert(destination.to_path_buf(), owner.to_string());
    Ok(())
}

/// Fail if `destination` is already claimed, without claiming it.
pub fn reject_reserved_destination(
    destinations: &StagedDestinations,
    destination: &Path,
    owner: &str,
) -> Result<(), Error> {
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

/// Interpret a declared path with either separator as a portable path.
pub fn portable_bundle_path(path: &str) -> PathBuf {
    PathBuf::from(path.replace('\\', "/"))
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn collect_files(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut files = Vec::new();
    if !dir.exists() {
        return Ok(files);
    }
    collect_files_inner(dir, &mut files)?;
    files.sort();
    Ok(files)
}

fn collect_files_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/bundle_staging/mod.rs"]
mod tests;
