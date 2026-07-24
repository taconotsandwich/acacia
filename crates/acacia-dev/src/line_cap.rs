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

// Files that predate the line-cap gate and still exceed it. Each entry freezes
// the file at its exact current line count: growth and shrink both fail so the
// debt can only be paid down, never expanded or forgotten. Splitting a file
// under the cap and deleting its entry is the sole exit path. Keep sorted by
// path.
const LEGACY_OVER_CAP: &[(&str, usize)] = &[
    ("crates/acacia-aseprite/tests/importer.rs", 647),
    (
        "crates/acacia-build/src/build/tests/content_group_tests.rs",
        641,
    ),
    (
        "crates/acacia-editor/src/state/node_instance_overrides.rs",
        697,
    ),
    (
        "crates/acacia-editor-shell/src/app/floating_forwarders.rs",
        673,
    ),
    (
        "crates/acacia-editor-shell/src/app/screenshot_harness/editor.rs",
        641,
    ),
    (
        "crates/acacia-editor-shell/src/app/tests/ui_resource_contracts.rs",
        659,
    ),
    ("crates/acacia-editor-shell/tests/viewport_render.rs", 668),
    ("crates/acacia-editor-shell/ui/bridge.slint", 684),
    (
        "crates/acacia-editor-shell/ui/dock/floating_window.slint",
        652,
    ),
    ("crates/acacia-editor-shell/ui/panels/graph.slint", 2070),
    ("crates/acacia-editor-shell/ui/widgets.slint", 859),
    ("crates/acacia-graph/src/command.rs", 764),
    ("crates/acacia-graph/src/source.rs", 1124),
    ("crates/acacia-graph/tests/transactions.rs", 718),
    ("crates/acacia-import/src/acaciadata_graph.rs", 892),
    ("crates/acacia-material/tests/authored_merge.rs", 659),
    (
        "crates/acacia-node/src/load/error_variant_tests/validation.rs",
        642,
    ),
    ("crates/acacia-shader/src/graph_authoring.rs", 1082),
    ("crates/acacia-shader/src/graph_compiler/emit.rs", 867),
    (
        "dotnet/Acacia/Engine/Tests/ProjectSettingsTests.RendererFeatures.cs",
        643,
    ),
];

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// File respects the cap, or a legacy file still matches its recorded count.
    Ok,
    /// Non-listed file over the cap; it must be split.
    OverCap,
    /// Legacy file whose count drifted from the frozen value in either
    /// direction. Split it under the cap or update its recorded count.
    LegacyDrifted { recorded: usize },
    /// Legacy file now within the cap; its stale entry must be deleted.
    LegacyConforms,
}

pub(super) fn line_cap(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just line-cap".to_string());
    }
    let root = super::workspace_root()?;
    let files = source_files(&root)?;
    let mut violations = Vec::new();
    let mut seen = vec![false; LEGACY_OVER_CAP.len()];
    for relative in files {
        if is_exempt(&relative) {
            continue;
        }
        let path = root.join(&relative);
        let contents = std::fs::read_to_string(&path)
            .map_err(|err| format!("read {}: {err}", path.display()))?;
        let lines = line_count(&contents);
        let index = legacy_index(&relative);
        if let Some(index) = index {
            seen[index] = true;
        }
        if let Some(message) = verdict_message(&relative, lines, verdict_for(index, lines)) {
            violations.push(message);
        }
    }
    for path in stale_entries(&seen) {
        violations.push(format!(
            "{path}: no longer present; delete its stale LEGACY_OVER_CAP entry"
        ));
    }

    if violations.is_empty() {
        println!("line cap: all authored source files respect the {LINE_CAP}-line cap");
        return Ok(());
    }
    for message in &violations {
        eprintln!("{message}");
    }
    Err(format!("{} line-cap violation(s)", violations.len()))
}

fn verdict_for(index: Option<usize>, lines: usize) -> Verdict {
    match index {
        Some(index) => {
            let recorded = LEGACY_OVER_CAP[index].1;
            if lines <= LINE_CAP {
                Verdict::LegacyConforms
            } else if lines == recorded {
                Verdict::Ok
            } else {
                Verdict::LegacyDrifted { recorded }
            }
        }
        None if lines > LINE_CAP => Verdict::OverCap,
        None => Verdict::Ok,
    }
}

#[cfg(test)]
fn classify(relative: &Path, lines: usize) -> Verdict {
    verdict_for(legacy_index(relative), lines)
}

fn verdict_message(relative: &Path, lines: usize, verdict: Verdict) -> Option<String> {
    match verdict {
        Verdict::Ok => None,
        Verdict::OverCap => Some(format!(
            "{}: {lines} lines exceed the {LINE_CAP}-line cap; split the file",
            relative.display()
        )),
        Verdict::LegacyDrifted { recorded } => Some(format!(
            "{}: {lines} lines no longer match the recorded {recorded}; split it under the \
             {LINE_CAP}-line cap or update its LEGACY_OVER_CAP count",
            relative.display()
        )),
        Verdict::LegacyConforms => Some(format!(
            "{}: {lines} lines is within the {LINE_CAP}-line cap; delete its stale \
             LEGACY_OVER_CAP entry",
            relative.display()
        )),
    }
}

fn stale_entries(seen: &[bool]) -> Vec<&'static str> {
    LEGACY_OVER_CAP
        .iter()
        .enumerate()
        .filter(|(index, _)| !seen[*index])
        .map(|(_, (path, _))| *path)
        .collect()
}

fn legacy_index(path: &Path) -> Option<usize> {
    LEGACY_OVER_CAP
        .iter()
        .position(|(entry, _)| path == Path::new(entry))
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

    #[test]
    fn legacy_table_is_path_sorted_and_over_cap() {
        for pair in LEGACY_OVER_CAP.windows(2) {
            assert!(
                Path::new(pair[0].0) < Path::new(pair[1].0),
                "{} must sort before {}",
                pair[0].0,
                pair[1].0
            );
        }
        for (path, recorded) in LEGACY_OVER_CAP {
            assert!(*recorded > LINE_CAP, "{path} is not actually over the cap");
        }
    }

    #[test]
    fn non_listed_file_over_cap_fails() {
        let path = Path::new("crates/acacia-node/src/save.rs");
        assert_eq!(classify(path, LINE_CAP + 1), Verdict::OverCap);
        assert_eq!(classify(path, LINE_CAP), Verdict::Ok);
    }

    #[test]
    fn listed_file_at_recorded_count_passes() {
        let (path, recorded) = LEGACY_OVER_CAP[0];
        assert_eq!(classify(Path::new(path), recorded), Verdict::Ok);
    }

    #[test]
    fn listed_file_above_recorded_count_fails() {
        let (path, recorded) = LEGACY_OVER_CAP[0];
        assert_eq!(
            classify(Path::new(path), recorded + 1),
            Verdict::LegacyDrifted { recorded }
        );
    }

    #[test]
    fn listed_file_below_recorded_count_fails() {
        let (path, recorded) = LEGACY_OVER_CAP[0];
        assert!(recorded > LINE_CAP + 1, "fixture must stay above the cap");
        assert_eq!(
            classify(Path::new(path), recorded - 1),
            Verdict::LegacyDrifted { recorded }
        );
    }

    #[test]
    fn listed_file_within_cap_demands_entry_removal() {
        let (path, _) = LEGACY_OVER_CAP[0];
        assert_eq!(classify(Path::new(path), LINE_CAP), Verdict::LegacyConforms);
        assert_eq!(
            classify(Path::new(path), LINE_CAP - 100),
            Verdict::LegacyConforms
        );
    }

    #[test]
    fn missing_legacy_file_is_reported_as_stale() {
        let mut seen = vec![true; LEGACY_OVER_CAP.len()];
        seen[0] = false;
        assert_eq!(stale_entries(&seen), vec![LEGACY_OVER_CAP[0].0]);
        assert!(stale_entries(&vec![true; LEGACY_OVER_CAP.len()]).is_empty());
    }
}
