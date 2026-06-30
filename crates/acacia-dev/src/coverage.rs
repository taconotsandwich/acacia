use std::{fs, io::Write, path::Path, process::Command};

use crate::{exit_status_label, require_tool_in_path, run_status, workspace_root};

pub(crate) fn coverage(args: Vec<String>) -> Result<(), String> {
    let options = CoverageOptions::parse(args)?;
    if options.help {
        print_coverage_help();
        return Ok(());
    }
    let root = workspace_root()?;
    let coverage_dir = root.join("coverage");
    if options.run_rust {
        run_rust_coverage(&root, &coverage_dir, &options)?;
    }
    if options.run_dotnet {
        run_dotnet_coverage(&root, &coverage_dir)?;
    }
    if options.open_html {
        let index = coverage_dir.join("rust/html/index.html");
        if index.is_file() {
            open_path_best_effort(&index);
        }
    }
    println!();
    println!(
        "==> Coverage complete. Reports in: {}",
        coverage_dir.display()
    );
    Ok(())
}

#[derive(Debug)]
struct CoverageOptions {
    run_rust: bool,
    run_dotnet: bool,
    emit_html: bool,
    open_html: bool,
    rust_package: Option<String>,
    help: bool,
}

impl Default for CoverageOptions {
    fn default() -> Self {
        Self {
            run_rust: true,
            run_dotnet: true,
            emit_html: false,
            open_html: false,
            rust_package: None,
            help: false,
        }
    }
}

impl CoverageOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--rust-only" => options.run_dotnet = false,
                "--dotnet-only" => options.run_rust = false,
                "--html" => options.emit_html = true,
                "--open" => {
                    options.emit_html = true;
                    options.open_html = true;
                }
                "-h" | "--help" | "help" => options.help = true,
                "-p" | "--package" => {
                    index += 1;
                    options.rust_package = Some(
                        args.get(index)
                            .ok_or_else(|| "--package needs a crate name".to_string())?
                            .clone(),
                    );
                }
                other => return Err(format!("unknown coverage option '{other}'")),
            }
            index += 1;
        }
        Ok(options)
    }
}

fn print_coverage_help() {
    println!("Usage: acacia-dev coverage [options]");
    println!();
    println!("Measures test coverage for the Rust workspace and the C# test projects.");
    println!("Report-only: this command never fails because coverage is low.");
    println!();
    println!("Options:");
    println!("  --rust-only        Only run Rust (cargo-llvm-cov) coverage.");
    println!("  --dotnet-only      Only run C# (coverlet) coverage.");
    println!("  -p, --package <c>  Limit Rust coverage to one crate (e.g. acacia-node).");
    println!("  --html             Also emit an HTML report (Rust) for local browsing.");
    println!("  --open             Open the Rust HTML report when done (implies --html).");
    println!("  -h, --help         Show this help.");
}

fn run_rust_coverage(
    root: &Path,
    coverage_dir: &Path,
    options: &CoverageOptions,
) -> Result<(), String> {
    require_tool_in_path("cargo-llvm-cov")?;
    println!();
    println!("==> Rust coverage (cargo-llvm-cov)");
    let rust_out = coverage_dir.join("rust");
    fs::create_dir_all(&rust_out).map_err(|err| format!("create {}: {err}", rust_out.display()))?;
    run_status(
        root,
        "cargo",
        &["llvm-cov".into(), "clean".into(), "--workspace".into()],
    )?;
    let mut scope = if let Some(package) = &options.rust_package {
        vec!["--package".to_string(), package.clone()]
    } else {
        vec!["--workspace".to_string()]
    };
    let mut no_report = vec!["llvm-cov".to_string(), "--no-report".to_string()];
    no_report.append(&mut scope);
    run_status(root, "cargo", &no_report)?;
    run_status(
        root,
        "cargo",
        &[
            "llvm-cov".into(),
            "report".into(),
            "--ignore-filename-regex".into(),
            COVERAGE_IGNORE_REGEX.into(),
            "--lcov".into(),
            "--output-path".into(),
            rust_out.join("lcov.info").display().to_string(),
        ],
    )?;
    let summary = run_capture(
        root,
        "cargo",
        &[
            "llvm-cov".into(),
            "report".into(),
            "--ignore-filename-regex".into(),
            COVERAGE_IGNORE_REGEX.into(),
            "--summary-only".into(),
        ],
    )?;
    std::io::stdout()
        .write_all(&summary)
        .map_err(|err| format!("write coverage summary to stdout: {err}"))?;
    fs::write(rust_out.join("summary.txt"), &summary)
        .map_err(|err| format!("write rust coverage summary: {err}"))?;
    if options.emit_html {
        run_status(
            root,
            "cargo",
            &[
                "llvm-cov".into(),
                "report".into(),
                "--ignore-filename-regex".into(),
                COVERAGE_IGNORE_REGEX.into(),
                "--html".into(),
                "--output-dir".into(),
                rust_out.join("html").display().to_string(),
            ],
        )?;
        println!(
            "HTML report: {}",
            rust_out.join("html/index.html").display()
        );
    }
    Ok(())
}

const COVERAGE_IGNORE_REGEX: &str = "(bindings/output/|crates/acacia-bindgen/|-derive/|/tests?/)";

fn run_dotnet_coverage(root: &Path, coverage_dir: &Path) -> Result<(), String> {
    require_tool_in_path("dotnet")?;
    println!();
    println!("==> C# coverage (coverlet)");
    let dotnet_out = coverage_dir.join("dotnet");
    fs::create_dir_all(&dotnet_out)
        .map_err(|err| format!("create {}: {err}", dotnet_out.display()))?;
    println!();
    println!("==> Building acacia-net cdylib (ffi feature) for C# FFI tests");
    run_status(
        root,
        "cargo",
        &[
            "build".into(),
            "-p".into(),
            "acacia-net".into(),
            "--features".into(),
            "ffi".into(),
        ],
    )?;
    for project in [
        "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
        "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj",
        "dotnet/Acacia/FieldScanner/Tests/ScannerTests.csproj",
    ] {
        println!();
        println!("==> dotnet test: {project}");
        run_status(
            root,
            "dotnet",
            &[
                "test".into(),
                project.into(),
                "--collect:XPlat Code Coverage".into(),
                "--settings".into(),
                root.join("dotnet/coverlet.runsettings")
                    .display()
                    .to_string(),
                "--results-directory".into(),
                dotnet_out.display().to_string(),
            ],
        )?;
    }
    println!("Cobertura reports under: {}", dotnet_out.display());
    Ok(())
}

fn run_capture(root: &Path, program: &str, args: &[String]) -> Result<Vec<u8>, String> {
    let output = Command::new(program)
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|err| format!("failed to start {program}: {err}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "{program} {} failed with {}{}{}",
            args.join(" "),
            exit_status_label(output.status),
            if stderr.trim().is_empty() { "" } else { ": " },
            stderr.trim()
        ))
    }
}

fn open_path_best_effort(path: &Path) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = Command::new(opener).arg(path).status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_coverage_options() {
        let options = CoverageOptions::parse(vec!["--rust-only".into(), "--html".into()]).unwrap();

        assert!(options.run_rust);
        assert!(!options.run_dotnet);
        assert!(options.emit_html);
        assert!(!options.open_html);
    }

    #[test]
    fn coverage_open_implies_html() {
        let options = CoverageOptions::parse(vec!["--open".into()]).unwrap();

        assert!(options.emit_html);
        assert!(options.open_html);
    }

    #[test]
    fn coverage_package_option_requires_value() {
        assert!(CoverageOptions::parse(vec!["--package".into()]).is_err());
    }
}
