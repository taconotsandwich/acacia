use std::{path::PathBuf, process::Command};

use super::{BuildContext, release_profile::resolved_command_env};

pub(super) fn apply(ctx: &BuildContext, command: &mut Command) {
    let mut roots = Vec::new();
    if let Some(home) = std::env::home_dir() {
        roots.push((home.clone(), "/home"));
        let cargo = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cargo"));
        roots.push((cargo, "/cargo"));
    }
    let engine = super::embedded_host::host_engine_root(ctx, &ctx.host_plugins);
    roots.push((engine.to_path_buf(), "/engine"));
    roots.push((ctx.project_dir.clone(), "/project"));
    append(command, &ctx.resolved_target.triple, &remap_flags(&roots));
}

/// One remapping for each spelling of each root. Rustc matches a prefix as
/// text, and Cargo hands it a path dependency as its manifest spells it.
fn remap_flags(roots: &[(PathBuf, &str)]) -> Vec<String> {
    let mut flags = Vec::new();
    for (root, replacement) in roots {
        let canonical = root.canonicalize().ok().filter(|canonical| canonical != root);
        for spelling in std::iter::once(root).chain(&canonical) {
            flags.push(format!("--remap-path-prefix={}={replacement}", spelling.display()));
        }
    }
    flags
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
    let target_key = format!("CARGO_TARGET_{}_RUSTFLAGS", triple.to_uppercase().replace('-', "_"));
    // Introducing target flags would suppress Cargo's configured build.rustflags.
    // Only remap when the build already supplies an explicit winning channel;
    // otherwise leave Cargo's config-file resolution intact.
    let Some(target_value) = resolved_command_env(command, &target_key) else {
        return;
    };
    let mut target_flags = target_value.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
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
