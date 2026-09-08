use std::{path::Path, process::Command};

use acacia_engine_packages::{editor_build_profile_root, list_editor_build_profiles};
use serde::Serialize;

const OUTPUT: &str = "target/acacia-dev/profile-builds";

#[derive(Serialize)]
struct Report {
    finished: bool,
    managed_failure: Option<String>,
    expected_profiles: Vec<String>,
    profiles: Vec<ProfileReport>,
}

#[derive(Serialize)]
struct ProfileReport {
    profile: String,
    command: Vec<String>,
    failure: Option<String>,
    log: String,
}

#[derive(clap::Parser)]
#[command(disable_help_flag = true, disable_version_flag = true, color = clap::ColorChoice::Never)]
struct Options {
    #[arg(long)]
    help: bool,
    /// Add a profile name, a profile TOML path, or a comma-separated package list.
    #[arg(long = "selection")]
    selections: Vec<String>,
}

pub(crate) fn run(args: Vec<String>) -> Result<(), String> {
    let arguments = acacia_dev_bundle::prepare_clap_args(&args, &["--selection"]);
    let options: Options = acacia_dev_bundle::parse_clap("packages builds", &arguments)?;
    if options.help {
        println!("Usage: just packages builds [--selection <profile-or-packages>]");
        println!(
            "Check managed boundaries, then build and stage every discovered profile normally."
        );
        println!("--selection adds a custom TOML profile or package list; repeatable.");
        return Ok(());
    }
    let root = crate::workspace_root()?;
    let mut profiles = list_editor_build_profiles(&editor_build_profile_root(&root))
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|profile| profile.id)
        .collect::<Vec<_>>();
    profiles.extend(options.selections.iter().cloned());
    profiles.sort();
    profiles.dedup();
    if profiles.is_empty() {
        return Err("no bundled profiles found".into());
    }
    let output = root.join(OUTPUT);
    std::fs::create_dir_all(&output).map_err(|error| error.to_string())?;
    let mut report = Report {
        finished: false,
        managed_failure: None,
        expected_profiles: profiles.clone(),
        profiles: Vec::new(),
    };
    write_report(&output, &report)?;
    let mut managed_args = vec!["--build".into()];
    for selection in options.selections {
        managed_args.extend(["--selection".into(), selection]);
    }
    report.managed_failure = crate::managed_profiles::run(managed_args).err();
    write_report(&output, &report)?;
    for (index, profile) in profiles.into_iter().enumerate() {
        let args = ["run", "-p", "acacia-dev", "--", "bundle", "build", &profile];
        let log = output.join(format!("{index}.log"));
        println!("bundle profile {profile}");
        let failure = crate::managed_profiles::logged(
            Command::new("cargo").current_dir(&root).args(args),
            &log,
        )
        .err();
        println!("  {}", failure.as_deref().unwrap_or("pass"));
        report.profiles.push(ProfileReport {
            profile: profile.clone(),
            command: std::iter::once("cargo")
                .chain(args)
                .map(str::to_string)
                .collect(),
            failure,
            log: log.display().to_string(),
        });
        write_report(&output, &report)?;
    }
    report.finished = true;
    write_report(&output, &report)?;
    let failed = report
        .profiles
        .iter()
        .filter(|profile| profile.failure.is_some())
        .count();
    println!(
        "bundle profiles: {} attempted, {failed} failed; {}",
        report.profiles.len(),
        output.join("report.json").display()
    );
    if failed != 0 || report.managed_failure.is_some() {
        return Err(format!(
            "{failed} normal profile builds failed; managed validation: {}",
            report.managed_failure.as_deref().unwrap_or("passed")
        ));
    }
    Ok(())
}

fn write_report(output: &Path, report: &Report) -> Result<(), String> {
    std::fs::write(
        output.join("report.json"),
        serde_json::to_vec_pretty(report).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("write profile build report: {error}"))
}
