use std::path::{Path, PathBuf};

use acacia_scripting_build::NativeAotBuilder;

use crate::workspace_root;

const ENGINE_PROJECT: &str = "dotnet/Acacia/Engine/Acacia.Engine.csproj";
const OUTPUT_DIR: &str = "target/acacia-dev/nativeaot-link";
const MAX_REPORTED_DIAGNOSTICS: usize = 40;
const MAX_REPORTED_TAIL_LINES: usize = 40;

pub(crate) fn nativeaot_link(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just nativeaot-link".to_string());
    }

    let root = workspace_root()?;
    let output_dir = root.join(OUTPUT_DIR);
    reset_output_dir(&output_dir)?;
    let library = publish(&root.join(ENGINE_PROJECT), &output_dir)?;
    println!(
        "NativeAOT compile-and-link gate: ILC published {}",
        library.display()
    );
    Ok(())
}

fn reset_output_dir(output_dir: &Path) -> Result<(), String> {
    if output_dir.exists() {
        std::fs::remove_dir_all(output_dir)
            .map_err(|err| format!("clear {}: {err}", output_dir.display()))?;
    }
    std::fs::create_dir_all(output_dir)
        .map_err(|err| format!("create {}: {err}", output_dir.display()))
}

/// Publish the managed engine assembly through ILC with the player NativeAOT
/// profile: `NativeAotBuilder` supplies `PublishAot`/`AcaciaNativeAot`, the host
/// RID, and the macOS `LIBRARY_PATH` hints the native link step needs, so this
/// exercises the same publish `acacia build --managed-mode nativeaot` runs.
fn publish(project: &Path, output_dir: &Path) -> Result<PathBuf, String> {
    NativeAotBuilder::new(project)
        .output_dir(output_dir)
        .configuration("Release")
        .msbuild_property("StripSymbols", "true")
        .build()
        .map_err(|error| failure_report(&error.to_string()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DiagnosticKind {
    Ilc,
    Link,
    Publish,
}

impl DiagnosticKind {
    fn label(self) -> &'static str {
        match self {
            Self::Ilc => "ilc",
            Self::Link => "link",
            Self::Publish => "publish",
        }
    }
}

fn failure_report(output: &str) -> String {
    let diagnostics = aot_diagnostics(output);
    if diagnostics.is_empty() {
        return format!(
            "NativeAOT compile-and-link gate: publishing {ENGINE_PROJECT} through ILC failed \
             without a recognized ILC, trim, or link diagnostic:\n{}",
            output_tail(output)
        );
    }

    let reported = diagnostics.len().min(MAX_REPORTED_DIAGNOSTICS);
    let mut report = format!(
        "NativeAOT compile-and-link gate: publishing {ENGINE_PROJECT} through ILC failed with {} \
         error(s)",
        diagnostics.len()
    );
    if reported < diagnostics.len() {
        report.push_str(&format!(" (first {reported} shown)"));
    }
    for (kind, line) in diagnostics.iter().take(reported) {
        report.push_str(&format!("\n  [{}] {line}", kind.label()));
    }
    report
}

/// Extract the ILC, trim, and native-link *errors* from a publish log.
///
/// Trim and AOT analysis *warnings* (IL2026/IL3050 and friends) are expected on
/// the current engine and are deliberately not collected: this gate proves the
/// managed boundary still compiles and links, not that it is warning-free.
fn aot_diagnostics(output: &str) -> Vec<(DiagnosticKind, String)> {
    let mut seen = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        let Some(kind) = classify(line) else {
            continue;
        };
        let entry = (kind, line.to_string());
        if !seen.contains(&entry) {
            seen.push(entry);
        }
    }
    seen
}

fn classify(line: &str) -> Option<DiagnosticKind> {
    if line.is_empty() {
        return None;
    }
    if is_native_link_failure(line) {
        return Some(DiagnosticKind::Link);
    }
    let code = error_code(line)?;
    Some(if code.starts_with("IL") {
        DiagnosticKind::Ilc
    } else {
        DiagnosticKind::Publish
    })
}

fn is_native_link_failure(line: &str) -> bool {
    line.starts_with("ld:")
        || line.starts_with("lld:")
        || line.contains("clang: error:")
        || line.contains("linker command failed")
}

fn error_code(line: &str) -> Option<&str> {
    let start = line.find(": error ")? + ": error ".len();
    let rest = &line[start..];
    let end = rest.find(':')?;
    let code = rest[..end].trim();
    (!code.is_empty() && code.chars().all(|value| value.is_ascii_alphanumeric())).then_some(code)
}

fn output_tail(output: &str) -> String {
    let lines = output.lines().collect::<Vec<_>>();
    let start = lines.len().saturating_sub(MAX_REPORTED_TAIL_LINES);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK_FAILURE: &str = "\
  Generating native code
/repo/dotnet/Acacia/Engine/Timeline/MethodCallBinder.cs(219): AOT analysis warning IL3050: Using member 'MakeGenericMethod' [/repo/dotnet/Acacia/Engine/Acacia.Engine.csproj]
/repo/dotnet/Acacia/Engine/ScriptRuntime.FieldMap.cs(173): warning IL3000: 'Assembly.Location.get' always returns an empty string [/repo/dotnet/Acacia/Engine/Acacia.Engine.csproj]
  ld: library 'ssl' not found
  clang: error: linker command failed with exit code 1 (use -v to see invocation)
/packages/microsoft.dotnet.ilcompiler/10.0.10/build/Microsoft.NETCore.Native.targets(389,5): error MSB3073: The command \"clang\" exited with code 1. [/repo/dotnet/Acacia/Engine/Acacia.Engine.csproj]
";

    #[test]
    fn command_rejects_arguments() {
        assert_eq!(
            nativeaot_link(vec!["unexpected".to_string()]),
            Err("usage: just nativeaot-link".to_string())
        );
    }

    #[test]
    fn native_link_failure_is_reported_over_the_surrounding_analysis_warnings() {
        let diagnostics = aot_diagnostics(LINK_FAILURE);
        assert_eq!(
            diagnostics
                .iter()
                .map(|(kind, _)| *kind)
                .collect::<Vec<_>>(),
            vec![
                DiagnosticKind::Link,
                DiagnosticKind::Link,
                DiagnosticKind::Publish
            ]
        );

        let report = failure_report(LINK_FAILURE);
        assert!(report.contains("failed with 3 error(s)"), "{report}");
        assert!(
            report.contains("[link] ld: library 'ssl' not found"),
            "{report}"
        );
        assert!(report.contains("[publish]"), "{report}");
        assert!(!report.contains("IL3050"), "{report}");
        assert!(!report.contains("IL3000"), "{report}");
    }

    #[test]
    fn trim_and_aot_analysis_warnings_alone_are_not_errors() {
        let warnings = LINK_FAILURE
            .lines()
            .filter(|line| line.contains("warning IL"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(aot_diagnostics(&warnings).is_empty());
    }

    #[test]
    fn ilc_and_publish_errors_are_separated_by_their_code() {
        let output = "\
/repo/dotnet/Acacia/Engine/Node.cs(12,9): error IL3054: Generic expansion failed [/repo/x.csproj]
/repo/dotnet/Acacia/Engine/Node.cs(14,9): error CS0246: The type or namespace name could not be found [/repo/x.csproj]
";
        assert_eq!(
            aot_diagnostics(output)
                .iter()
                .map(|(kind, _)| *kind)
                .collect::<Vec<_>>(),
            vec![DiagnosticKind::Ilc, DiagnosticKind::Publish]
        );
    }

    #[test]
    fn repeated_diagnostics_are_collapsed() {
        let output = "  ld: library 'ssl' not found\n  ld: library 'ssl' not found\n";
        assert_eq!(aot_diagnostics(output).len(), 1);
    }

    #[test]
    fn a_failure_without_diagnostics_falls_back_to_the_output_tail() {
        let report = failure_report("dotnet publish failed: exit code: Some(134)\nabort trap\n");
        assert!(
            report.contains("without a recognized ILC, trim, or link diagnostic"),
            "{report}"
        );
        assert!(report.contains("abort trap"), "{report}");
    }
}
