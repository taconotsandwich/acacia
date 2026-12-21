//! Reporting and freshness CLI for Rust naming policies and the checked-in
//! Rust public API list.
//!
//! Usage:
//! - `naming-policy report [--verbose]`
//! - `naming-policy check`
//! - `naming-policy rust-public-api --write`
//! - `naming-policy rust-public-api --check`
//! - `naming-policy script-seed [--output <path>] [--rust-api <path>]`
//! - `naming-policy script-surface-audit [--verbose]`

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use acacia_dev_policy::naming_policy::{self, rust_public_api, script_seed, script_surface_audit};
use acacia_dev_support::workspace_root;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let root = match workspace_root() {
        Ok(root) => root,
        Err(error) => {
            eprintln!("naming-policy: failed to find workspace root: {error}");
            return ExitCode::from(2);
        }
    };

    match args.first().map(String::as_str) {
        Some("report") => {
            let verbose = args.iter().any(|arg| arg == "--verbose" || arg == "-v");
            run_report(&root, false, verbose)
        }
        Some("check") => {
            let verbose = args.iter().any(|arg| arg == "--verbose" || arg == "-v");
            run_report(&root, true, verbose)
        }
        Some("rust-public-api") => run_public_api(&root, &args[1..]),
        Some("script-seed") => run_script_seed(&root, &args[1..]),
        Some("script-surface-audit") => {
            let verbose = args.iter().any(|arg| arg == "--verbose" || arg == "-v");
            run_script_surface_audit(&root, verbose)
        }
        _ => {
            eprintln!(
                "usage: naming-policy <report [--verbose] | check [--verbose] \
                 | rust-public-api <--write|--check> | script-seed [--output <path>] [--rust-api <path>] \
                 | script-surface-audit [--verbose]>"
            );
            ExitCode::from(2)
        }
    }
}

fn run_report(root: &std::path::Path, fail_on_findings: bool, verbose: bool) -> ExitCode {
    let reports = match naming_policy::run_all_rules(root) {
        Ok(reports) => reports,
        Err(error) => {
            eprintln!("naming-policy: {error}");
            return ExitCode::from(2);
        }
    };

    let mut total = 0usize;
    for report in &reports {
        total += report.violations.len();
        println!("{}: {} findings", report.rule, report.violations.len());
        for (location, count) in report.top_locations(10) {
            println!("  {count:>4}  {location}");
        }
        if verbose {
            for violation in &report.violations {
                println!("  {violation}");
            }
        }
    }
    println!("total Rust naming findings: {total}");

    if fail_on_findings && total > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn run_public_api(root: &std::path::Path, args: &[String]) -> ExitCode {
    match args {
        [flag] if flag == "--write" => match rust_public_api::write_checked_in_list(root) {
            Ok(count) => {
                println!("wrote {count} entries to {}", rust_public_api::RUST_PUBLIC_API_PATH);
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("naming-policy: {error}");
                ExitCode::FAILURE
            }
        },
        [flag] if flag == "--check" => match rust_public_api::check_freshness(root) {
            Ok(()) => {
                println!("{} is fresh", rust_public_api::RUST_PUBLIC_API_PATH);
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("naming-policy: {error}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: naming-policy rust-public-api <--write|--check>");
            ExitCode::from(2)
        }
    }
}

fn run_script_seed(root: &std::path::Path, args: &[String]) -> ExitCode {
    let mut output_path: Option<PathBuf> = None;
    let mut rust_api_path: Option<PathBuf> = None;
    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--output" | "-o" => {
                let Some(value) = args.get(idx + 1) else {
                    eprintln!("naming-policy script-seed: --output requires a path");
                    return ExitCode::from(2);
                };
                output_path = Some(PathBuf::from(value));
                idx += 2;
            }
            "--rust-api" => {
                let Some(value) = args.get(idx + 1) else {
                    eprintln!("naming-policy script-seed: --rust-api requires a path");
                    return ExitCode::from(2);
                };
                rust_api_path = Some(PathBuf::from(value));
                idx += 2;
            }
            other => {
                eprintln!("naming-policy script-seed: unknown argument `{other}`");
                return ExitCode::from(2);
            }
        }
    }

    let rows = match script_seed::collect_script_seed(root, rust_api_path.as_deref()) {
        Ok(rows) => rows,
        Err(error) => {
            eprintln!("naming-policy script-seed: {error}");
            return ExitCode::FAILURE;
        }
    };
    let rendered = script_seed::render_seed_tsv(&rows);
    if let Some(path) = output_path {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(error) = fs::create_dir_all(parent)
        {
            eprintln!("naming-policy script-seed: create {}: {error}", parent.display());
            return ExitCode::FAILURE;
        }
        if let Err(error) = fs::write(&path, &rendered) {
            eprintln!("naming-policy script-seed: write {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
        println!("wrote {} seed entries to {}", rows.len(), path.display());
        for (crate_name, count) in script_seed::counts_by_crate(&rows) {
            println!("  {count:>4}  {crate_name}");
        }
    } else {
        print!("{rendered}");
    }
    ExitCode::SUCCESS
}

fn run_script_surface_audit(root: &std::path::Path, verbose: bool) -> ExitCode {
    let reports = match script_surface_audit::run_workspace_audit(root) {
        Ok(reports) => reports,
        Err(error) => {
            eprintln!("naming-policy script-surface-audit: {error}");
            return ExitCode::from(2);
        }
    };

    let mut total = 0usize;
    for report in &reports {
        total += report.violations.len();
        println!("{}: {} findings", report.rule, report.violations.len());
        for (location, count) in report.top_locations(10) {
            println!("  {count:>4}  {location}");
        }
        if verbose {
            for violation in &report.violations {
                println!("  {violation}");
            }
        }
    }
    println!("total script-surface audit findings: {total}");

    if total > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
