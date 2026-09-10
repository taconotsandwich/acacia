use std::{path::Path, process::Command};

use super::{release_profile::resolved_command_env, workspace_root};

pub(super) fn apply(project: &Path, triple: &str, command: &mut Command) {
    let mut roots = Vec::new();
    if let Some(home) = std::env::home_dir() {
        roots.push((home.clone(), "/home"));
        let cargo = std::env::var_os("CARGO_HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| home.join(".cargo"));
        roots.push((cargo, "/cargo"));
    }
    roots.push((workspace_root(), "/engine"));
    roots.push((project.to_path_buf(), "/project"));
    let flags = roots
        .into_iter()
        .map(|(root, replacement)| {
            let root = root.canonicalize().unwrap_or(root);
            format!("--remap-path-prefix={}={replacement}", root.display())
        })
        .collect::<Vec<_>>();
    append(command, triple, &flags);
}

fn append(command: &mut Command, triple: &str, flags: &[String]) {
    let encoded = resolved_command_env(command, "CARGO_ENCODED_RUSTFLAGS");
    let plain = resolved_command_env(command, "RUSTFLAGS");
    if encoded.is_some() || plain.is_some() {
        let mut inherited = encoded.unwrap_or_else(|| {
            plain
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("\x1f")
        });
        for flag in flags {
            if !inherited.is_empty() {
                inherited.push('\x1f');
            }
            inherited.push_str(flag);
        }
        command
            .env("CARGO_ENCODED_RUSTFLAGS", inherited)
            .env_remove("RUSTFLAGS");
        return;
    }
    let target_key = format!(
        "CARGO_TARGET_{}_RUSTFLAGS",
        triple.to_uppercase().replace('-', "_")
    );
    let mut target_flags = resolved_command_env(command, &target_key)
        .map(|value| {
            value
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    command.env_remove(&target_key);
    target_flags.extend_from_slice(flags);
    let value = toml::Value::Array(target_flags.into_iter().map(toml::Value::String).collect());
    command
        .arg("--config")
        .arg(format!("target.\"{triple}\".rustflags={value}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remapping_preserves_encoded_flags_and_paths_with_spaces() {
        let mut command = Command::new("cargo");
        command.env("CARGO_ENCODED_RUSTFLAGS", "-C\x1fpanic=abort");
        append(
            &mut command,
            "x86_64-unknown-linux-gnu",
            &["--remap-path-prefix=/some path=/project".into()],
        );
        assert_eq!(
            resolved_command_env(&command, "CARGO_ENCODED_RUSTFLAGS").unwrap(),
            "-C\x1fpanic=abort\x1f--remap-path-prefix=/some path=/project"
        );
    }

    #[test]
    fn target_flags_remain_target_scoped() {
        let mut command = Command::new("cargo");
        command
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env_remove("RUSTFLAGS");
        command.env(
            "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS",
            "-C target-feature=+atomics",
        );
        append(
            &mut command,
            "wasm32-unknown-unknown",
            &["--remap-path-prefix=/some path=/project".into()],
        );
        let config = command.get_args().last().unwrap().to_str().unwrap();
        let parsed: toml::Table = toml::from_str(config).unwrap();
        assert_eq!(
            parsed["target"]["wasm32-unknown-unknown"]["rustflags"]
                .as_array()
                .unwrap(),
            &vec![
                toml::Value::String("-C".into()),
                "target-feature=+atomics".into(),
                "--remap-path-prefix=/some path=/project".into()
            ]
        );
        assert!(resolved_command_env(&command, "CARGO_ENCODED_RUSTFLAGS").is_none());
    }
}
