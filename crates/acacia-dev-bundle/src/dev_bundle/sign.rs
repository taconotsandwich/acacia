use std::{env, path::Path, process::Command};

use super::{file_ops::write_text_file, process::run_status};

/// The environment variable that overrides dev-signing identity selection.
/// An explicit `-` or empty value opts out; any other value is used verbatim
/// as the `codesign` identity.
const IDENTITY_ENV: &str = "ACACIA_DEV_SIGN_IDENTITY";

/// `get-task-allow` keeps `lldb`/debugger attach working against the signed dev
/// binaries. Deliberately no hardened runtime and no JIT entitlements: this is
/// the fast dev loop, not the notarized package path (package.rs owns that,
/// with the hardened-runtime `ENGINE_ENTITLEMENTS`).
const DEV_ENTITLEMENTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>com.apple.security.get-task-allow</key>
	<true/>
</dict>
</plist>
"#;

/// Parse `security find-identity -v -p codesigning` output, returning the
/// 40-hex hashes of the "Apple Development" identities.
///
/// Each identity line has the form `  N) <40-hex> "<name>"`; the trailing
/// `N valid identities found` summary and any malformed line are ignored. Only
/// Apple Development identities are returned — a Developer ID is a
/// distribution identity, not the get-task-allow-capable development one the
/// dev loop wants.
pub(super) fn parse_codesigning_identities(output: &str) -> Vec<String> {
    let mut hashes = Vec::new();
    for line in output.lines() {
        // Drop the `  N)` ordinal prefix; the hash is the first token after it.
        let Some((_, rest)) = line.split_once(')') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some((hash, remainder)) = rest.split_once(char::is_whitespace) else {
            continue;
        };
        if hash.len() != 40 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            continue;
        }
        let Some(name) = remainder
            .trim()
            .strip_prefix('"')
            .and_then(|name| name.strip_suffix('"'))
        else {
            continue;
        };
        if name.starts_with("Apple Development") {
            hashes.push(hash.to_string());
        }
    }
    hashes
}

/// Resolve which identity, if any, to sign the dev binaries with.
///
/// An env override of `-` or `""` is an explicit opt-out (`None`); any other
/// override is used as-is. With no override, a lone detected identity is used;
/// zero or 2+ detected identities are ambiguous, so signing is skipped.
pub(super) fn resolve_signing_identity(
    env_override: Option<&str>,
    detected: &[String],
) -> Option<String> {
    match env_override {
        Some("-") | Some("") => None,
        Some(identity) => Some(identity.to_string()),
        None => match detected {
            [only] => Some(only.clone()),
            _ => None,
        },
    }
}

/// Run `security find-identity` and return the detected Apple Development
/// identity hashes. Any failure to run or read `security` is treated as no
/// identities, so a missing tool never aborts the build.
fn detect_codesigning_identities() -> Vec<String> {
    let output = match Command::new("security")
        .args(["find-identity", "-v", "-p", "codesigning"])
        .output()
    {
        Ok(output) if output.status.success() => output,
        _ => return Vec::new(),
    };
    parse_codesigning_identities(&String::from_utf8_lossy(&output.stdout))
}

/// Resolve the dev-signing identity from the environment and keychain, warning
/// once when the choice is ambiguous.
fn dev_signing_identity() -> Option<String> {
    let env_override = env::var(IDENTITY_ENV).ok();
    let detected = detect_codesigning_identities();
    let resolved = resolve_signing_identity(env_override.as_deref(), &detected);
    if resolved.is_none() && env_override.is_none() && detected.len() >= 2 {
        println!(
            "dev signing: {} codesigning identities found; set {IDENTITY_ENV} to pick one (skipping)",
            detected.len()
        );
    }
    resolved
}

/// Re-sign the staged dev binaries in place with a stable identity so macOS
/// keeps TCC grants (and `lldb` attach) across rebuilds.
///
/// A no-op when no identity resolves (the machine keeps its unsigned behavior).
/// The binaries are the real cargo outputs the staged `.app` symlinks point at,
/// so signing them gives the whole bundle a stable per-identifier cdhash — the
/// bundle directory itself cannot be signed while its `Contents/MacOS` entries
/// are symlinks, and is deliberately left alone.
pub(super) fn sign_dev_binaries(root: &Path, binaries: &[(&Path, &str)]) -> Result<(), String> {
    let Some(identity) = dev_signing_identity() else {
        return Ok(());
    };
    let entitlements = super::app_stage_dir(root).join("dev.entitlements");
    write_text_file(&entitlements, DEV_ENTITLEMENTS)?;
    let identifiers: Vec<&str> = binaries.iter().map(|(_, identifier)| *identifier).collect();
    println!(
        "dev signing: {} with identity {identity}",
        identifiers.join(", ")
    );
    for (path, identifier) in binaries {
        run_status(
            root,
            "codesign",
            &[
                "--force".to_string(),
                "--sign".to_string(),
                identity.clone(),
                "--identifier".to_string(),
                (*identifier).to_string(),
                "--entitlements".to_string(),
                entitlements.display().to_string(),
                "--timestamp=none".to_string(),
                path.display().to_string(),
            ],
        )?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/dev_bundle/sign/mod.rs"]
mod tests;
