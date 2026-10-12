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
    // Introducing target flags would suppress Cargo's configured build.rustflags.
    // Only remap when the build already supplies an explicit winning channel;
    // otherwise leave Cargo's config-file resolution intact.
    let Some(target_value) = resolved_command_env(command, &target_key) else {
        return;
    };
    let mut target_flags = target_value
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    command.env_remove(&target_key);
    target_flags.extend_from_slice(flags);
    let value = toml::Value::Array(target_flags.into_iter().map(toml::Value::String).collect());
    command
        .arg("--config")
        .arg(format!("target.\"{triple}\".rustflags={value}"));
}

#[cfg(test)]
#[path = "../tests/build/release_paths/mod.rs"]
mod tests;
