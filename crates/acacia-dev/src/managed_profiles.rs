mod msbuild;

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_engine_packages::managed_sources::{
    profile_matrix, ManagedProfileCase, ManagedSourceCatalog, PROJECTS,
};
use serde::Serialize;

const OUTPUT: &str = "target/acacia-dev/managed-profiles";
const VERIFIER: &str = "dotnet/Acacia/Engine/PackageSurfaceVerifier/PackageSurfaceVerifier.csproj";

#[derive(Debug, clap::Parser)]
#[command(disable_help_flag = true, disable_version_flag = true, color = clap::ColorChoice::Never)]
struct Options {
    #[arg(long)]
    help: bool,
    /// Compile each selection and check its public managed API after source validation.
    #[arg(long)]
    build: bool,
    /// Print the resolved matrix without evaluating or building projects.
    #[arg(long)]
    list: bool,
    /// Run one matrix case or one of its covered selection names.
    #[arg(long)]
    case: Option<String>,
    /// Add a named profile, a profile TOML path, or a comma-separated package list.
    #[arg(long = "selection")]
    selections: Vec<String>,
}

#[derive(Serialize)]
struct Report {
    mode: &'static str,
    complete_matrix: bool,
    finished: bool,
    expected_cases: Vec<String>,
    cases: Vec<CaseReport>,
}

#[derive(Serialize)]
struct CaseReport {
    case: ManagedProfileCase,
    failures: Vec<String>,
    logs: Vec<PathBuf>,
}

pub(crate) fn run(args: Vec<String>) -> Result<(), String> {
    let arguments = acacia_dev_bundle::prepare_clap_args(&args, &["--case", "--selection"]);
    let options: Options = acacia_dev_bundle::parse_clap("packages managed", &arguments)?;
    if options.help {
        println!("Usage: just packages managed [--list] [--build] [--case <case>] [--selection <profile-or-packages>]");
        println!(
            "Default: evaluate managed compile inputs for every profile and package selection."
        );
        println!("  --list   print the resolved matrix without evaluating projects");
        println!("  --build  compile selections and verify their public API surfaces");
        println!("  --case   restrict the run to one case or covered selection name");
        println!("  --selection  add a custom TOML profile or package list; repeatable");
        return Ok(());
    }
    let root = crate::workspace_root()?;
    let catalog = ManagedSourceCatalog::load(&root)?;
    let mut cases = profile_matrix(&root, &options.selections)?;
    if let Some(selection) = &options.case {
        cases.retain(|case| &case.id == selection || case.selections.contains(selection));
        if cases.is_empty() {
            return Err(format!("unknown managed profile selection {selection}"));
        }
    }
    if options.list {
        println!(
            "{}",
            serde_json::to_string_pretty(&cases).map_err(|error| error.to_string())?
        );
        return Ok(());
    }
    let mismatches = acacia_engine_packages::managed_sources::sync_reports(&root, false)?
        .into_iter()
        .flat_map(|report| report.mismatches)
        .collect::<Vec<_>>();
    if !mismatches.is_empty() {
        return Err(format!(
            "managed source catalog is inconsistent:\n{}",
            mismatches.join("\n")
        ));
    }

    let output = root.join(OUTPUT);
    std::fs::create_dir_all(&output).map_err(|error| error.to_string())?;
    let mut report = Report {
        mode: if options.build { "build" } else { "sources" },
        complete_matrix: options.case.is_none(),
        finished: false,
        expected_cases: cases.iter().map(|case| case.id.clone()).collect(),
        cases: Vec::new(),
    };
    write_report(&output, &report)?;
    if options.build {
        build_verifier(&root, &output)?;
    }
    for case in cases {
        println!(
            "managed profile {}: {}",
            case.id,
            case.selections.join(", ")
        );
        let mut result = CaseReport {
            case,
            failures: Vec::new(),
            logs: Vec::new(),
        };
        let directory = output.join(report.mode).join(&result.case.id);
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        for project in &catalog.projects {
            if project.project == PROJECTS[1] && !result.case.editor {
                continue;
            }
            let name = Path::new(&project.project)
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap();
            let log = directory.join(format!("{name}.evaluation.log"));
            result.logs.push(log.clone());
            let evaluation = match msbuild::evaluate(&root, project, &result.case, &directory, &log)
            {
                Ok(evaluation) => evaluation,
                Err(error) => {
                    result.failures.push(error);
                    continue;
                }
            };
            let expected = project.selected_files(&result.case.packages.iter().cloned().collect());
            let failures = msbuild::source_mismatches(project, &expected, &evaluation);
            if !failures.is_empty() {
                result.failures.extend(failures);
                continue;
            }
            if options.build {
                let log = directory.join(format!("{name}.build.log"));
                result.logs.push(log.clone());
                let mut command = Command::new("dotnet");
                command
                    .current_dir(&root)
                    .args(["build", &project.project, "--nologo", "--no-incremental"])
                    .args(msbuild::properties(&root, &result.case, &directory));
                if let Err(error) = logged(&mut command, &log) {
                    result
                        .failures
                        .push(format!("{}: {error}", project.project));
                    continue;
                }
            }
        }
        println!(
            "  {}",
            if result.failures.is_empty() {
                "pass"
            } else {
                "FAIL"
            }
        );
        for failure in &result.failures {
            println!("  {failure}");
        }
        report.cases.push(result);
        // Retain completed observations even when a later case is interrupted.
        write_report(&output, &report)?;
    }
    report.finished = true;
    write_report(&output, &report)?;
    let failed = report
        .cases
        .iter()
        .filter(|case| !case.failures.is_empty())
        .count();
    println!(
        "managed profiles: {} cases, {failed} failed; {}",
        report.cases.len(),
        output
            .join(format!("{}-report.json", report.mode))
            .display()
    );
    if failed == 0 {
        Ok(())
    } else {
        Err(format!("{failed} managed profile cases failed"))
    }
}

fn write_report(directory: &Path, report: &Report) -> Result<(), String> {
    let path = directory.join(format!("{}-report.json", report.mode));
    let text = serde_json::to_vec_pretty(report).map_err(|error| error.to_string())?;
    std::fs::write(&path, text).map_err(|error| format!("write {}: {error}", path.display()))
}

fn build_verifier(root: &Path, output: &Path) -> Result<(), String> {
    let directory = output.join("verifier");
    logged(
        Command::new("dotnet")
            .current_dir(root)
            .args(["build", VERIFIER, "--nologo", "--no-incremental"])
            .arg(format!("-p:ArtifactsPath={}", directory.display())),
        &output.join("verifier-build.log"),
    )?;
    let binary = directory.join("bin/PackageSurfaceVerifier/debug/PackageSurfaceVerifier.dll");
    let log = output.join("verifier-self-test.log");
    logged(Command::new("dotnet").arg(&binary).arg("--self-test"), &log)?;
    Ok(())
}

pub(super) fn logged(command: &mut Command, log: &Path) -> Result<Vec<u8>, String> {
    let output = command
        .output()
        .map_err(|error| format!("start {command:?}: {error}"))?;
    let mut text = output.stdout.clone();
    text.extend_from_slice(&output.stderr);
    std::fs::write(log, &text).map_err(|error| format!("write {}: {error}", log.display()))?;
    if !output.status.success() {
        let diagnostics = String::from_utf8_lossy(&text)
            .lines()
            .filter(|line| {
                line.contains("error ")
                    || line.contains("error:")
                    || line.contains("error[")
                    || line.contains("just task:")
                    || line.contains("Exception")
                    || line.contains("surface mismatch")
                    || line.contains("Missing public")
                    || line.contains("Excluded ")
            })
            .take(8)
            .map(str::to_string)
            .collect::<BTreeSet<_>>();
        return Err(format!(
            "command exited {}; log: {}\n{}",
            output.status,
            log.display(),
            diagnostics.into_iter().collect::<Vec<_>>().join("\n")
        ));
    }
    Ok(output.stdout)
}

#[cfg(test)]
#[path = "tests/managed_profiles.rs"]
mod tests;
