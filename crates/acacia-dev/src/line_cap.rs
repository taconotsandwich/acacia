use std::path::{Path, PathBuf};

const LINE_CAP: usize = 640;
const GENERATED_EXEMPTIONS: [&str; 6] = [
    "bindings/output/acacia.h",
    "bindings/output/ffi_retain.rs",
    "bindings/output/ffi_types.rs",
    "dotnet/Acacia/Engine/FfiTypes.g.cs",
    "dotnet/Acacia/Engine/NativeMethods.g.cs",
    "dotnet/Acacia/Engine/UI/UiAbi.g.cs",
];
const VENDORED_ROOT: &str = "third_party";

// Files that predate the line-cap gate and still exceed it. Each entry freezes
// the file at its exact current line count: growth and shrink both fail so the
// debt can only be paid down, never expanded or forgotten. Splitting a file
// under the cap and deleting its entry is the sole exit path. Keep sorted by
// path.
const LEGACY_OVER_CAP: &[(&str, usize)] = &[
    (
        "crates/acacia-editor/src/state/node_instance_overrides.rs",
        697,
    ),
    (
        "crates/acacia-editor-shell/ui/dock/floating_window.slint",
        654,
    ),
    ("crates/acacia-editor-shell/ui/panels/graph.slint", 2071),
    ("crates/acacia-editor-shell/ui/widgets.slint", 859),
    ("crates/acacia-graph/src/command.rs", 764),
    ("crates/acacia-graph/src/source.rs", 1124),
    ("crates/acacia-graph/tests/transactions.rs", 718),
    ("crates/acacia-material/tests/authored_merge.rs", 659),
    ("crates/acacia-shader/src/graph_authoring.rs", 1068),
    ("crates/acacia-shader/src/graph_compiler/emit.rs", 867),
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
        return Err("usage: just check line-cap".to_string());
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
    let files = crate::git_source_files::enumerate(
        root,
        [],
        "list workspace files",
        "git returned a non-UTF-8 workspace path",
        |command| command.output(),
        |relative| {
            let relative = PathBuf::from(relative);
            (root.join(&relative).is_file() && is_source(&relative)).then_some(relative)
        },
    )?;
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
    path.starts_with(VENDORED_ROOT)
        || GENERATED_EXEMPTIONS
            .iter()
            .any(|exemption| path == Path::new(exemption))
}

fn line_count(contents: &str) -> usize {
    contents.lines().count()
}

#[cfg(test)]
#[path = "tests/line_cap/mod.rs"]
mod tests;
