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
        Err("usage: just check nativeaot".to_string())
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
