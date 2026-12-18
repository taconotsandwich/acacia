use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;

use crate::platform::{BuildProfile, TargetPlatform};

/// The products of a project that [`clean_products`] removes. A field left
/// `None` matches every value: the default selector matches every product.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CleanSelector {
    pub role: Option<RuntimeRole>,
    pub target: Option<TargetPlatform>,
    pub profile: Option<BuildProfile>,
}

/// The folders below the builds and caches roots that hold products. The
/// project-tests product shares the layout but belongs to no role.
const PRODUCT_FOLDERS: [&str; 3] = ["client", "server", "tests"];

/// Remove the build products of the project at `project_dir` that `selector`
/// names, with the caches that make their next build incremental, and return
/// the folders removed.
///
/// A selector that names a role, a target or a profile removes the matching
/// `<role>/<target token>/<profile>` product folders and leaves the project's
/// tests alone unless it names no role. The default selector removes every
/// product folder. Anything else below the builds root, the editor's own
/// output and the caches shared across products among it, the import caches
/// and the package caches are never removed.
pub fn clean_products(project_dir: &Path, selector: &CleanSelector) -> io::Result<Vec<PathBuf>> {
    let builds = acacia_paths::project_builds_dir(project_dir);
    let caches = acacia_paths::project_cache_dir(project_dir);
    let mut removed = Vec::new();
    if *selector == CleanSelector::default() {
        for folder in PRODUCT_FOLDERS {
            remove(&builds.join(folder), &mut removed)?;
            remove(&caches.join(folder), &mut removed)?;
        }
        return Ok(removed);
    }
    let roles = selector
        .role
        .map_or(PRODUCT_FOLDERS.to_vec(), |role| vec![role.as_str()]);
    for root in [&builds, &caches] {
        for role in &roles {
            for target in read_dir_or_empty(&root.join(role))? {
                if !selector
                    .target
                    .is_none_or(|wanted| matches_target(&target.file_name().to_string_lossy(), wanted))
                {
                    continue;
                }
                for profile in read_dir_or_empty(&target.path())? {
                    if selector
                        .profile
                        .is_none_or(|wanted| profile.file_name() == wanted.cargo_profile())
                    {
                        remove(&profile.path(), &mut removed)?;
                    }
                }
            }
        }
    }
    Ok(removed)
}

/// Whether the target folder `token` holds products of `target`: a bare
/// target's folder carries the name of its host profile after the token.
fn matches_target(token: &str, target: TargetPlatform) -> bool {
    let wanted = target.package_token();
    if target == TargetPlatform::Bare {
        token.strip_prefix(wanted).is_some_and(|rest| rest.starts_with('-'))
    } else {
        token == wanted
    }
}

fn read_dir_or_empty(dir: &Path) -> io::Result<Vec<fs::DirEntry>> {
    match fs::read_dir(dir) {
        Ok(entries) => entries.collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn remove(path: &Path, removed: &mut Vec<PathBuf>) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Ok(()) => {
            removed.push(path.to_path_buf());
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
