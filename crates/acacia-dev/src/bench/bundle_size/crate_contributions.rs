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
mod tests {
    use super::*;

    #[test]
    fn cargo_bloat_output_is_sorted_and_preserves_totals() {
        let parsed = parse_output(
            br#"{"file-size":1200,"text-section-size":900,"crates":[{"name":"small","size":20},{"name":"large","size":700}]}"#,
        )
        .unwrap();
        assert_eq!(parsed.file_bytes, 1200);
        assert_eq!(parsed.text_bytes, 900);
        assert_eq!(parsed.crates[0].name, "large");
        assert_eq!(parsed.crates[1].name, "small");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crates.tsv");
        write_report(&path, &parsed).unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "crate\ttext-bytes\n\
             @diagnostic-file\t1200\n\
             @text-section\t900\n\
             large\t700\n\
             small\t20\n"
        );
    }

    #[test]
    fn cargo_bloat_output_rejects_empty_and_duplicate_contributions() {
        assert!(parse_output(br#"{"file-size":0,"text-section-size":0,"crates":[]}"#).is_err());
        assert!(
            parse_output(
                br#"{"file-size":10,"text-section-size":8,"crates":[{"name":"same","size":4},{"name":"same","size":4}]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn cargo_bloat_rebuild_uses_the_exact_baked_shader_library() {
        let command = cargo_bloat_command(
            Path::new("/generated/runtime-host"),
            "aarch64-apple-darwin",
            Path::new("/build/shaders.acsl"),
        );
        assert_eq!(
            command.get_current_dir(),
            Some(Path::new("/generated/runtime-host"))
        );
        assert_eq!(
            command
                .get_envs()
                .find(|(key, _)| *key == "ACACIA_SHADER_LIBRARY_PATH")
                .and_then(|(_, value)| value),
            Some(Path::new("/build/shaders.acsl").as_os_str())
        );
        assert_eq!(
            command
                .get_envs()
                .find(|(key, _)| *key == "ACACIA_SERVER")
                .map(|(_, value)| value),
            Some(None)
        );
    }
}
