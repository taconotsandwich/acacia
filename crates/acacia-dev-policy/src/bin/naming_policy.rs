//! Reporting and freshness CLI for Rust naming policies and the checked-in
//! Rust public API list.
//!
//! Usage:
//! - `naming-policy report [--verbose]`
//! - `naming-policy check`
//! - `naming-policy rust-public-api --write`
//! - `naming-policy rust-public-api --check`

#![forbid(unsafe_code)]

use std::env;
use std::process::ExitCode;

use acacia_dev_policy::naming_policy::{self, rust_public_api};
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
        _ => {
            eprintln!(
                "usage: naming-policy <report [--verbose] | check [--verbose] | rust-public-api <--write|--check>>"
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
