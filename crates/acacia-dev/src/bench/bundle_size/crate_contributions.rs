use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde::Deserialize;

pub(super) struct CrateContributionMeasurement {
    pub(super) path: PathBuf,
    pub(super) json_path: PathBuf,
    pub(super) file_bytes: u64,
    pub(super) text_bytes: u64,
}

#[derive(Deserialize)]
struct CargoBloatOutput {
    #[serde(rename = "file-size")]
    file_bytes: u64,
    #[serde(rename = "text-section-size")]
    text_bytes: u64,
    crates: Vec<CargoBloatCrate>,
}

#[derive(Deserialize)]
struct CargoBloatCrate {
    name: String,
    size: u64,
}

pub(super) fn measure(
    host_dir: &Path,
    target: &str,
    shader_library: &Path,
    report_dir: &Path,
) -> Result<CrateContributionMeasurement, String> {
    if !shader_library.is_file() {
        return Err(format!(
            "baked shader library for cargo-bloat does not exist: {}",
            shader_library.display()
        ));
    }
    let output = cargo_bloat_command(host_dir, target, shader_library)
        .output()
        .map_err(|error| format!("start cargo-bloat for generated runtime host: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo-bloat for generated runtime host failed with {}:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let parsed = parse_output(&output.stdout)?;
    fs::create_dir_all(report_dir).map_err(|error| {
        format!(
            "create bundle measurement directory {}: {error}",
            report_dir.display()
        )
    })?;
    let json_path = report_dir.join("crate-contributions.json");
    fs::write(&json_path, &output.stdout).map_err(|error| {
        format!(
            "write cargo-bloat JSON report {}: {error}",
            json_path.display()
        )
    })?;
    let path = report_dir.join("crate-contributions.tsv");
    write_report(&path, &parsed)?;
    Ok(CrateContributionMeasurement {
        path,
        json_path,
        file_bytes: parsed.file_bytes,
        text_bytes: parsed.text_bytes,
    })
}

fn cargo_bloat_command(host_dir: &Path, target: &str, shader_library: &Path) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(host_dir)
        .args([
            "bloat",
            "--release",
            "--locked",
            "--target",
            target,
            "--bin",
            "acacia-runtime",
            "--crates",
            "-n",
            "0",
            "--message-format",
            "json",
        ])
        .env("ACACIA_SHADER_LIBRARY_PATH", shader_library)
        .env_remove("ACACIA_SERVER");
    command
}

fn parse_output(bytes: &[u8]) -> Result<CargoBloatOutput, String> {
    let mut parsed = serde_json::from_slice::<CargoBloatOutput>(bytes)
        .map_err(|error| format!("parse cargo-bloat JSON output: {error}"))?;
    if parsed.file_bytes == 0 || parsed.text_bytes == 0 || parsed.crates.is_empty() {
        return Err("cargo-bloat returned an empty runtime contribution report".to_string());
    }
    let mut names = BTreeSet::new();
    for contribution in &parsed.crates {
        if contribution.name.is_empty() {
            return Err("cargo-bloat returned an unnamed crate contribution".to_string());
        }
        if !names.insert(contribution.name.clone()) {
            return Err(format!(
                "cargo-bloat returned duplicate crate '{}'",
                contribution.name
            ));
        }
    }
    parsed.crates.sort_by(|left, right| {
        right
            .size
            .cmp(&left.size)
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(parsed)
}

fn write_report(path: &Path, measurement: &CargoBloatOutput) -> Result<(), String> {
    let mut report = format!(
        "crate\ttext-bytes\n@diagnostic-file\t{}\n@text-section\t{}\n",
        measurement.file_bytes, measurement.text_bytes
    );
    for contribution in &measurement.crates {
        if contribution
            .name
            .chars()
            .any(|character| matches!(character, '\t' | '\n' | '\r'))
        {
            return Err(format!(
                "cargo-bloat crate name is not TSV-safe: {:?}",
                contribution.name
            ));
        }
        report.push_str(&contribution.name);
        report.push('\t');
        report.push_str(&contribution.size.to_string());
        report.push('\n');
    }
    fs::write(path, report).map_err(|error| {
        format!(
            "write crate contribution report {}: {error}",
            path.display()
        )
    })
}

#[cfg(test)]
#[path = "../../tests/bench/bundle_size/crate_contributions/mod.rs"]
mod tests;
