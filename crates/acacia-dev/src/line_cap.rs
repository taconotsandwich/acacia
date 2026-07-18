use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};

const LINE_CAP: usize = 640;
const GENERATED_EXEMPTIONS: [&str; 5] = [
    "bindings/output/acacia.h",
    "bindings/output/ffi_retain.rs",
    "bindings/output/ffi_types.rs",
    "dotnet/Acacia/Engine/FfiTypes.g.cs",
    "dotnet/Acacia/Engine/NativeMethods.g.cs",
];

pub(super) fn line_cap(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just line-cap".to_string());
    }
    let root = super::workspace_root()?;
    let files = source_files(&root)?;
    let mut violations = Vec::new();
    for relative in files {
        if is_exempt(&relative) {
            continue;
        }
        let path = root.join(&relative);
        let contents = std::fs::read_to_string(&path)
            .map_err(|err| format!("read {}: {err}", path.display()))?;
        let lines = line_count(&contents);
        if lines > LINE_CAP {
            violations.push((relative, lines));
        }
    }

    if violations.is_empty() {
        println!("line cap: all authored source files are at most {LINE_CAP} lines");
        return Ok(());
    }
    for (path, lines) in &violations {
        eprintln!("{}: {lines} lines", path.display());
    }
    Err(format!(
        "{} authored source file(s) exceed the {LINE_CAP}-line cap",
        violations.len()
    ))
}

fn source_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ])
        .output()
        .map_err(|err| format!("list workspace files: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "list workspace files failed with {}",
            output.status
        ));
    }

    let mut files = BTreeSet::new();
    for bytes in output.stdout.split(|byte| *byte == 0) {
        if bytes.is_empty() {
            continue;
        }
        let relative = PathBuf::from(
            std::str::from_utf8(bytes)
                .map_err(|_| "git returned a non-UTF-8 workspace path".to_string())?,
        );
        if root.join(&relative).is_file() && is_source(&relative) {
            files.insert(relative);
        }
    }
    Ok(files.into_iter().collect())
}

fn is_source(path: &Path) -> bool {
    if matches!(
        path.file_name().and_then(|name| name.to_str()),
        Some("justfile" | "Justfile" | "pre-commit")
    ) {
        return true;
    }
    matches!(
        path.extension().and_then(|extension| extension.to_str()),
        Some("rs" | "cs" | "slint" | "wgsl" | "h" | "sh")
    )
}

fn is_exempt(path: &Path) -> bool {
    GENERATED_EXEMPTIONS
        .iter()
        .any(|exemption| path == Path::new(exemption))
}

fn line_count(contents: &str) -> usize {
    contents.lines().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_scope_is_exact() {
        for path in [
            "src/lib.rs",
            "Engine.cs",
            "panel.slint",
            "shader.wgsl",
            "api.h",
            "script.sh",
            "justfile",
            ".acacia/hooks/pre-commit",
        ] {
            assert!(is_source(Path::new(path)), "{path}");
        }
        for path in ["Cargo.toml", "README.md", "asset.json", "shader.spv"] {
            assert!(!is_source(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn only_generated_outputs_are_exempt() {
        for path in GENERATED_EXEMPTIONS {
            assert!(is_exempt(Path::new(path)), "{path}");
        }
        assert!(!is_exempt(Path::new("crates/acacia-node/src/save.rs")));
        assert!(!is_exempt(Path::new(
            "dotnet/Acacia/Engine/HandWritten.g.cs"
        )));
    }

    #[test]
    fn line_count_handles_a_missing_final_newline() {
        assert_eq!(line_count("one\ntwo\n"), 2);
        assert_eq!(line_count("one\ntwo"), 2);
        assert_eq!(line_count(""), 0);
    }
}
