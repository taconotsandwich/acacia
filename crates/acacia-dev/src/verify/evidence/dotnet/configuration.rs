use std::collections::BTreeSet;

pub(super) fn dotnet_argument_contract_error(
    project: &str,
    args: &[&str],
    filter: Option<&str>,
    artifacts_path: Option<&str>,
    allowed_properties: &[&str],
    results_directory: &str,
) -> Option<String> {
    const BROWSER_FILTER: &str = "FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_";
    let property_set = allowed_properties.iter().copied().collect::<BTreeSet<_>>();
    if property_set.len() != allowed_properties.len() {
        return Some("dotnet-test-target duplicates declared MSBuild properties".to_string());
    }
    let expected_browser_properties = [
        "-p:AcaciaBrowser=true",
        "-p:AcaciaSkipNativeBuild=true",
        "-p:SkipCargoBuildForTests=true",
    ]
    .into_iter()
    .collect::<BTreeSet<_>>();
    match filter {
        None if artifacts_path.is_none() && property_set.is_empty() => {}
        None
            if project == "dotnet/Acacia/Testing/Tests/Acacia.Testing.Tests.csproj"
                && artifacts_path == Some("target/acacia-dev/managed-testing")
                && property_set == BTreeSet::from(["-p:AcaciaEditor=true"]) => {}
        Some(BROWSER_FILTER)
            if artifacts_path == Some("target/acacia-dev/managed-browser-network-contract")
                && property_set == expected_browser_properties => {}
        None => return Some(
            "unfiltered dotnet-test-target commands require a modeled project configuration to declare artifacts or MSBuild properties"
                .to_string(),
        ),
        Some(other) => {
            return Some(format!(
                "dotnet-test-target does not model filter `{other}`"
            ))
        }
    }
    let mut seen_options = BTreeSet::new();
    let mut properties = BTreeSet::new();
    let mut index = 2usize;
    while index < args.len() {
        let arg = args[index];
        match arg {
            "--nologo" => {
                if !seen_options.insert("--nologo") {
                    return Some("dotnet-test-target duplicates `--nologo`".to_string());
                }
                index += 1;
            }
            "--logger" | "-l" | "--filter" | "--artifacts-path" | "--results-directory" => {
                let canonical = if arg == "-l" { "--logger" } else { arg };
                if canonical != "--logger" && !seen_options.insert(canonical) {
                    return Some(format!(
                        "dotnet-test-target duplicates option `{canonical}`"
                    ));
                }
                let Some(value) = args.get(index + 1).copied() else {
                    return Some(format!(
                        "dotnet-test-target option `{arg}` is missing its value"
                    ));
                };
                if value.is_empty() || value.starts_with('-') || value.starts_with('@') {
                    return Some(format!(
                        "dotnet-test-target option `{arg}` has invalid value `{value}`"
                    ));
                }
                if arg == "--artifacts-path"
                    && (!value.starts_with("target/acacia-dev/")
                        || value.split('/').any(|part| part == ".."))
                {
                    return Some(
                        "dotnet-test-target artifacts path must stay under target/acacia-dev"
                            .to_string(),
                    );
                }
                if arg == "--artifacts-path" && Some(value) != artifacts_path {
                    return Some(format!(
                        "dotnet-test-target artifacts path `{value}` does not match {artifacts_path:?}"
                    ));
                }
                if arg == "--results-directory" && value != results_directory {
                    return Some(format!(
                        "dotnet-test-target results directory `{value}` does not match `{results_directory}`"
                    ));
                }
                index += 2;
            }
            _ if arg.starts_with("-p:") => {
                let property = &arg[3..];
                if !properties.insert(property) {
                    return Some(format!(
                        "dotnet-test-target duplicates MSBuild property `{property}`"
                    ));
                }
                let expected_filter = format!("VSTestTestCaseFilter={}", filter.unwrap_or(""));
                if arg != "-p:VSTestNoBuild=false"
                    && property != expected_filter
                    && !allowed_properties.contains(&arg)
                {
                    return Some(format!(
                        "dotnet-test-target does not allow MSBuild property `{property}`"
                    ));
                }
                index += 1;
            }
            _ => {
                return Some(format!(
                    "dotnet-test-target does not allow command argument `{arg}`"
                ))
            }
        }
    }
    if !seen_options.contains("--nologo") {
        return Some("dotnet-test-target requires exactly one `--nologo`".to_string());
    }
    if !seen_options.contains("--results-directory") {
        return Some("dotnet-test-target requires exactly one `--results-directory`".to_string());
    }
    if !properties.contains("VSTestNoBuild=false") {
        return Some("dotnet-test-target must force `VSTestNoBuild=false`".to_string());
    }
    let expected_filter = format!("VSTestTestCaseFilter={}", filter.unwrap_or(""));
    if !properties.contains(expected_filter.as_str()) {
        return Some(format!("dotnet-test-target must force `{expected_filter}`"));
    }
    None
}
