use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use clap::ValueEnum;
use toml_edit::DocumentMut;

use crate::{
    process_helpers::exit_status_label,
    workspace_artifacts::{require_produced, ArtifactKind},
    workspace_root,
};

const PROJECT_DIR: &str = "project";
const STAGED_DIR: &str = "staged";
const RECEIPT: &str = "receipt.txt";
// Both probes share this CLI build, outside the output folders that their
// reset steps delete. It stays out of the fixtures folder because its `acacia`
// and `acacia-import-worker` use other features under the same names.
pub(super) const CLI_TARGET: &str = "target/acacia-dev/nostd-host/cli-target";

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum ProbeHost {
    Desktop,
    Bare,
}

#[derive(Debug, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    color = clap::ColorChoice::Never
)]
struct ProbeOptions {
    #[arg(value_enum)]
    host: ProbeHost,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    help: bool,
}

pub(super) fn nostd_host_probe(args: Vec<String>) -> Result<(), String> {
    let clap_args = acacia_dev_bundle::prepare_clap_args(&args, &["--out"]);
    let options: ProbeOptions = acacia_dev_bundle::parse_clap("nostd-host-probe", &clap_args)?;
    if options.help {
        print_help();
        return Ok(());
    }
    run_probe(options.host, &options.out)
}

fn print_help() {
    println!("cargo run -p acacia-dev -- nostd-host-probe <desktop|bare> --out <dir>");
}

fn run_probe(host: ProbeHost, out: &Path) -> Result<(), String> {
    let root = workspace_root()?;
    let out = absolute_from(&root, out);
    let project = out.join(PROJECT_DIR);
    let staged = out.join(STAGED_DIR);
    reset_probe_outputs(&project, &staged, &out.join(RECEIPT))?;
    fs::create_dir_all(&out).map_err(|error| format!("create {}: {error}", out.display()))?;

    let cli = build_cli(&root)?;
    run_checked(
        Command::new(&cli)
            .current_dir(&out)
            .arg("new")
            .arg(PROJECT_DIR)
            .args(["--template", "sample-nostd-minimal", "--no-git"]),
        "scaffold sample-nostd-minimal project",
    )?;

    if host == ProbeHost::Bare {
        edit_bare_manifest(&project.join("acacia.toml"))?;
    }

    run_checked(
        Command::new(&cli)
            .current_dir(&project)
            .env_remove("CARGO_BUILD_TARGET")
            .args(probe_build_args(host)),
        "build sample-nostd-minimal project",
    )?;

    let artifacts = match host {
        ProbeHost::Desktop => stage_desktop_artifacts(&project, &staged)?,
        ProbeHost::Bare => stage_bare_artifacts(&project, &staged)?,
    };
    let exe_bytes = artifact_size(&artifacts[0])?;
    let staticlib_bytes = (host == ProbeHost::Bare)
        .then(|| artifact_size(&staged.join("libacacia_host.a")))
        .transpose()?;
    let staged_paths = artifacts
        .iter()
        .map(|path| relative_slash_path(&out, path))
        .collect::<Result<Vec<_>, _>>()?;
    fs::write(
        out.join(RECEIPT),
        receipt_text(exe_bytes, staticlib_bytes, &staged_paths),
    )
    .map_err(|error| format!("write {}: {error}", out.join(RECEIPT).display()))?;
    require_produced(&out, RECEIPT, ArtifactKind::File)?;
    if host == ProbeHost::Bare {
        require_produced(
            &out,
            &format!("{STAGED_DIR}/libacacia_host.a"),
            ArtifactKind::File,
        )?;
    }
    Ok(())
}

fn absolute_from(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

fn reset_probe_outputs(project: &Path, staged: &Path, receipt: &Path) -> Result<(), String> {
    for dir in [project, staged] {
        if dir.exists() {
            fs::remove_dir_all(dir)
                .map_err(|error| format!("remove {}: {error}", dir.display()))?;
        }
    }
    if receipt.exists() {
        fs::remove_file(receipt)
            .map_err(|error| format!("remove {}: {error}", receipt.display()))?;
    }
    Ok(())
}

fn build_cli(root: &Path) -> Result<PathBuf, String> {
    let target_dir = root.join(CLI_TARGET);
    run_checked(
        Command::new("cargo")
            .current_dir(root)
            .env_remove("CARGO_BUILD_TARGET")
            .args([
                "build",
                "--locked",
                "-p",
                "acacia-cli",
                "--features",
                "build",
                "--target-dir",
            ])
            .arg(&target_dir),
        "build Acacia CLI",
    )?;
    run_checked(
        Command::new("cargo")
            .current_dir(root)
            .env_remove("CARGO_BUILD_TARGET")
            .args([
                "build",
                "--locked",
                "-p",
                "acacia-import",
                "--bin",
                "acacia-import-worker",
                "--features",
                "import-worker",
                "--target-dir",
            ])
            .arg(&target_dir),
        "build Acacia import worker",
    )?;
    let cli = target_dir.join("debug").join(executable_name("acacia"));
    if !cli.is_file() {
        return Err(format!("Acacia CLI build produced no {}", cli.display()));
    }
    let worker = target_dir
        .join("debug")
        .join(executable_name("acacia-import-worker"));
    if !worker.is_file() {
        return Err(format!(
            "Acacia import worker build produced no {}",
            worker.display()
        ));
    }
    Ok(cli)
}

fn executable_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn run_checked(command: &mut Command, label: &str) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|error| format!("{label}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label} failed with {}", exit_status_label(status)))
    }
}

fn probe_build_args(host: ProbeHost) -> Vec<&'static str> {
    let mut args = vec!["build", "--profile", "release"];
    if host == ProbeHost::Bare {
        args.extend(["--target", "bare"]);
    }
    args.push("--size-report");
    args
}

fn edit_bare_manifest(path: &Path) -> Result<(), String> {
    let manifest =
        fs::read_to_string(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let edited = bare_manifest_packages_after_probe_edit(&manifest)?;
    fs::write(path, edited).map_err(|error| format!("write {}: {error}", path.display()))
}

fn bare_manifest_packages_after_probe_edit(manifest: &str) -> Result<String, String> {
    let mut document = manifest
        .parse::<DocumentMut>()
        .map_err(|error| format!("parse generated acacia.toml: {error}"))?;
    let enabled = document["engine"]["packages"]["enabled"]
        .as_array_mut()
        .ok_or_else(|| {
            "generated acacia.toml has no [engine.packages].enabled array".to_string()
        })?;
    for package in ["acacia-platform-build", "acacia-platform-bare"] {
        if !enabled.iter().any(|value| value.as_str() == Some(package)) {
            enabled.push(package);
        }
    }
    Ok(document.to_string())
}

fn stage_desktop_artifacts(project: &Path, staged: &Path) -> Result<Vec<PathBuf>, String> {
    let linked = desktop_linked_dir(project)?;
    let executable = linked.join(PROJECT_DIR);
    run_checked(
        Command::new(&executable)
            .current_dir(&linked)
            .args(["--ticks", "60"]),
        "run desktop no_std host",
    )?;

    let staged_executable = staged.join(PROJECT_DIR);
    let staged_content = staged.join("data/content.image");
    copy_artifact(&executable, &staged_executable)?;
    copy_artifact(&linked.join("data/content.image"), &staged_content)?;
    Ok(vec![staged_executable, staged_content])
}

fn desktop_linked_dir(project: &Path) -> Result<PathBuf, String> {
    let build = project.join("builds");
    let entries =
        fs::read_dir(&build).map_err(|error| format!("read {}: {error}", build.display()))?;
    let mut matches = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("read {}: {error}", build.display()))?;
        let linked = entry.path().join("release/linked");
        if linked.join(PROJECT_DIR).is_file() {
            matches.push(linked);
        }
    }
    match matches.as_slice() {
        [linked] => Ok(linked.clone()),
        _ => Err(format!(
            "expected one desktop linked host under {}; found {}",
            build.display(),
            matches.len()
        )),
    }
}

fn stage_bare_artifacts(project: &Path, staged: &Path) -> Result<Vec<PathBuf>, String> {
    let bundle = project
        .join("builds/bare/handheld/bundle")
        .join(PROJECT_DIR);
    let names = [
        "acacia-runtime-linkcheck",
        "libacacia_host.a",
        "acacia_host.h",
        "data/content.image",
    ];
    names
        .into_iter()
        .map(|name| {
            let destination = staged.join(name);
            copy_artifact(&bundle.join(name), &destination)?;
            Ok(destination)
        })
        .collect()
}

fn copy_artifact(source: &Path, destination: &Path) -> Result<(), String> {
    if !source.is_file() {
        return Err(format!("probe artifact is missing: {}", source.display()));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    fs::copy(source, destination).map_err(|error| {
        format!(
            "copy {} to {}: {error}",
            source.display(),
            destination.display()
        )
    })?;
    Ok(())
}

fn artifact_size(path: &Path) -> Result<u64, String> {
    fs::metadata(path)
        .map(|metadata| metadata.len())
        .map_err(|error| format!("stat {}: {error}", path.display()))
}

fn relative_slash_path(root: &Path, path: &Path) -> Result<String, String> {
    path.strip_prefix(root)
        .map(|relative| relative.to_string_lossy().replace('\\', "/"))
        .map_err(|_| format!("{} is outside {}", path.display(), root.display()))
}

fn receipt_text(exe_bytes: u64, staticlib_bytes: Option<u64>, artifacts: &[String]) -> String {
    let mut receipt = format!("status=ok\nexe_bytes={exe_bytes}\n");
    if let Some(bytes) = staticlib_bytes {
        receipt.push_str(&format!("staticlib_bytes={bytes}\n"));
    }
    for artifact in artifacts {
        receipt.push_str("artifact=");
        receipt.push_str(artifact);
        receipt.push('\n');
    }
    receipt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_build_args_select_the_requested_host_shape() {
        assert_eq!(
            probe_build_args(ProbeHost::Desktop),
            ["build", "--profile", "release", "--size-report"]
        );
        assert_eq!(
            probe_build_args(ProbeHost::Bare),
            [
                "build",
                "--profile",
                "release",
                "--target",
                "bare",
                "--size-report"
            ]
        );
    }

    #[test]
    fn bare_manifest_edit_adds_both_platform_packages_once() {
        let manifest =
            "[engine.packages]\nenabled = [\"acacia-script-rs\", \"acacia-platform-build\"]\n";
        let edited = bare_manifest_packages_after_probe_edit(manifest).unwrap();
        let document = edited.parse::<DocumentMut>().unwrap();
        let packages = document["engine"]["packages"]["enabled"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|value| value.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            packages,
            [
                "acacia-script-rs",
                "acacia-platform-build",
                "acacia-platform-bare"
            ]
        );
    }

    #[test]
    fn receipt_lists_sizes_and_each_staged_artifact() {
        assert_eq!(
            receipt_text(
                123,
                Some(456),
                &[
                    "staged/acacia-runtime-linkcheck".to_string(),
                    "staged/libacacia_host.a".to_string(),
                ]
            ),
            "status=ok\nexe_bytes=123\nstaticlib_bytes=456\nartifact=staged/acacia-runtime-linkcheck\nartifact=staged/libacacia_host.a\n"
        );
    }
}
