use std::path::{Path, PathBuf};

use crate::error::PkgError;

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

#[cfg(test)]
mod tests {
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
}
