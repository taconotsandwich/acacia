use std::path::{Path, PathBuf};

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
pub fn collect_package_scripts(package_dir: &Path, script_patterns: &[String]) -> Vec<PathBuf> {
    let mut scripts = Vec::new();
    for pattern in script_patterns {
        let full_pattern = package_dir.join(pattern);
        if let Ok(paths) = glob::glob(full_pattern.to_str().unwrap_or("")) {
            for path in paths.flatten() {
                scripts.push(path);
            }
        } else {
            // If glob fails, try a simple directory walk for .cs files
            let dir = package_dir.join(
                pattern
                    .split("**")
                    .next()
                    .unwrap_or("")
                    .trim_end_matches('/'),
            );
            if dir.exists() {
                walk_cs_files(&dir, &mut scripts);
            }
        }
    }
    scripts
}

fn walk_cs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk_cs_files(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("cs") {
                out.push(path);
            }
        }
    }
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

        let scripts = collect_package_scripts(pkg_dir, &["dotnet/PixelFx/**/*.cs".to_string()]);

        assert_eq!(scripts.len(), 2);
        assert!(scripts.iter().all(|p| p.extension().unwrap() == "cs"));
    }

    #[test]
    fn no_scripts_returns_empty() {
        let dir = tempfile::tempdir().unwrap();
        let scripts = collect_package_scripts(dir.path(), &["dotnet/Nothing/**/*.cs".to_string()]);
        assert!(scripts.is_empty());
    }
}
