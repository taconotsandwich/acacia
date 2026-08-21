use std::path::{Path, PathBuf};

use crate::error::PkgError;
use crate::manifest::PackageManifest;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageScriptProject {
    pub package_name: String,
    pub project_path: PathBuf,
    pub script_count: usize,
}

/// Convert a package name to a PascalCase assembly name.
/// e.g. `pixel-fx` -> `PixelFx`, `ui-toolkit` -> `UiToolkit`
pub fn package_assembly_name(pkg_name: &str) -> String {
    pkg_name
        .split(['-', '_', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let upper: String = first.to_uppercase().collect();
                    upper + chars.as_str()
                }
            }
        })
        .collect()
}

/// Collect C# source files from a package checkout matching the export glob patterns.
/// Returns file paths relative to the package checkout directory.
pub fn collect_package_scripts(
    package_dir: &Path,
    script_patterns: &[String],
) -> Result<Vec<PathBuf>, PkgError> {
    let mut scripts = Vec::new();
    for pattern in script_patterns {
        let full_pattern = package_dir.join(pattern);
        let pattern_str = full_pattern
            .to_str()
            .ok_or_else(|| PkgError::InvalidScriptExport {
                pattern: pattern.clone(),
                reason: "pattern path is not valid UTF-8".to_string(),
            })?;
        let paths = glob::glob(pattern_str).map_err(|e| PkgError::InvalidScriptExport {
            pattern: pattern.clone(),
            reason: e.to_string(),
        })?;
        for path in paths {
            let path = path.map_err(|e| PkgError::InvalidScriptExport {
                pattern: pattern.clone(),
                reason: e.to_string(),
            })?;
            if path.is_dir() {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("cs") {
                return Err(PkgError::InvalidScriptExport {
                    pattern: pattern.clone(),
                    reason: format!("matched non-C# file {}", path.display()),
                });
            }
            scripts.push(path);
        }
    }
    scripts.sort();
    scripts.dedup();
    Ok(scripts)
}

pub fn resolve_package_script_projects(
    package_dirs: &[(String, PathBuf)],
) -> Result<Vec<PackageScriptProject>, PkgError> {
    let mut projects = Vec::new();
    for (name, dir) in package_dirs {
        let manifest = PackageManifest::load(dir)?;
        let patterns = &manifest.exports.scripts;
        if patterns.is_empty() {
            continue;
        }

        let scripts = collect_package_scripts(dir, patterns)?;
        if scripts.is_empty() {
            return Err(PkgError::InvalidScriptExport {
                pattern: format!("{name}: exports.scripts"),
                reason: "no C# scripts matched".to_string(),
            });
        }

        let assembly_name = package_assembly_name(name);
        let dotnet_dir = dir.join(format!("dotnet/{assembly_name}"));
        let project_path =
            find_csproj(&dotnet_dir).ok_or_else(|| PkgError::InvalidScriptExport {
                pattern: format!("{name}: exports.scripts"),
                reason: format!("no .csproj was found in {}", dotnet_dir.display()),
            })?;
        projects.push(PackageScriptProject {
            package_name: name.clone(),
            project_path: project_path.canonicalize()?,
            script_count: scripts.len(),
        });
    }

    projects.sort_by(|left, right| left.project_path.cmp(&right.project_path));
    projects.dedup_by(|left, right| left.project_path == right.project_path);
    Ok(projects)
}

fn find_csproj(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    entries
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().and_then(|extension| extension.to_str()) == Some("csproj"))
}

#[cfg(test)]
#[path = "tests/csharp/mod.rs"]
mod tests;
