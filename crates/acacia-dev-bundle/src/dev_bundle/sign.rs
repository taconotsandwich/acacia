use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_paths::install::{Bundle, Tool};

use super::{BundleError, file_ops::write_text_file, process::run_status, stage::macos_editor_helper_app_path};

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
pub(super) fn resolve_signing_identity(env_override: Option<&str>, detected: &[String]) -> Option<String> {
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

/// The warning for an ambiguous choice: with no override, two or more
/// detected identities leave signing skipped until one is picked.
pub(super) fn ambiguous_identity_warning(env_override: Option<&str>, detected: &[String]) -> Option<String> {
    (env_override.is_none() && detected.len() >= 2).then(|| {
        format!(
            "dev signing: {} codesigning identities found; set {IDENTITY_ENV} to pick one (skipping)",
            detected.len()
        )
    })
}

/// Resolve the dev-signing identity from the environment and keychain, warning
/// once when the choice is ambiguous.
fn dev_signing_identity() -> Option<String> {
    let env_override = env::var(IDENTITY_ENV).ok();
    let detected = detect_codesigning_identities();
    if let Some(warning) = ambiguous_identity_warning(env_override.as_deref(), &detected) {
        println!("{warning}");
    }
    resolve_signing_identity(env_override.as_deref(), &detected)
}

/// The stable dev signing identifier of each tool, which macOS keys TCC grants
/// on. The launcher's and the editor's are their app bundles' identifiers.
pub(super) fn dev_identifier(tool: Tool) -> &'static str {
    match tool {
        Tool::Launcher => "dev.acacia",
        Tool::Editor => "dev.acacia.editor",
        Tool::PlayChild => "dev.acacia.play-child",
        Tool::Cli => "dev.acacia.cli",
        Tool::ImportWorker => "dev.acacia.import-worker",
    }
}

/// Signs dev code with one identity and the dev entitlements.
pub(super) struct DevSigner<'a> {
    output: &'a Path,
    identity: String,
    entitlements: PathBuf,
}

impl<'a> DevSigner<'a> {
    pub(super) fn new(output: &'a Path, identity: String) -> Result<Self, BundleError> {
        let entitlements = super::app_stage_dir(output).join("dev.entitlements");
        write_text_file(&entitlements, DEV_ENTITLEMENTS)?;
        Ok(Self {
            output,
            identity,
            entitlements,
        })
    }

    /// The signer for the resolved dev identity, or `None` when none resolves.
    fn resolve(output: &'a Path) -> Result<Option<Self>, BundleError> {
        dev_signing_identity()
            .map(|identity| Self::new(output, identity))
            .transpose()
    }

    fn sign(&self, path: &Path, identifier: &str) -> Result<(), BundleError> {
        run_status(
            self.output,
            "codesign",
            &[
                "--force".to_string(),
                "--sign".to_string(),
                self.identity.clone(),
                "--identifier".to_string(),
                identifier.to_string(),
                "--entitlements".to_string(),
                self.entitlements.display().to_string(),
                "--timestamp=none".to_string(),
                path.display().to_string(),
            ],
        )
    }

    /// Seal a real-file copy of the dev `.app` inside out, then verify that
    /// every bundle seal holds.
    pub(super) fn seal_app(&self, app: &Path) -> Result<(), BundleError> {
        for (code, identifier) in dev_app_signing_plan(app) {
            self.sign(&code, &identifier)?;
        }
        run_status(
            self.output,
            "codesign",
            &[
                "--verify".to_string(),
                "--deep".to_string(),
                "--strict".to_string(),
                app.display().to_string(),
            ],
        )
    }
}

/// Re-sign the staged dev binaries in place with a stable identity so macOS
/// keeps TCC grants (and `lldb` attach) across rebuilds.
///
/// A no-op when no identity resolves (the machine keeps its unsigned behavior).
/// The binaries are the real cargo outputs the staged `.app` symlinks point at,
/// so signing them gives the whole bundle a stable per-identifier cdhash — the
/// bundle directory itself cannot be signed while its `Contents/MacOS` entries
/// are symlinks, and is deliberately left alone. A dev install seals its
/// real-file copy instead ([`seal_dev_app`]).
pub(super) fn sign_dev_binaries(output: &Path, binaries: &[(&Path, &str)]) -> Result<(), BundleError> {
    let Some(signer) = DevSigner::resolve(output)? else {
        return Ok(());
    };
    let identifiers: Vec<&str> = binaries.iter().map(|(_, identifier)| *identifier).collect();
    println!(
        "dev signing: {} with identity {}",
        identifiers.join(", "),
        signer.identity
    );
    for (path, identifier) in binaries {
        signer.sign(path, identifier)?;
    }
    Ok(())
}

/// The codesign calls that seal an installed dev `.app`, nested code before
/// the bundle that holds it: the native libraries, the helper's play child,
/// the editor helper, the outer app's other tools, then the outer app. Signing
/// a bundle signs its main executable, so the launcher and the editor need no
/// call of their own.
pub(super) fn dev_app_signing_plan(app: &Path) -> Vec<(PathBuf, String)> {
    let bundle = Bundle::macos(app.join("Contents"));
    let mut libs: Vec<PathBuf> = std::fs::read_dir(bundle.native_libs_dir())
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .collect();
    libs.sort();
    let mut plan: Vec<(PathBuf, String)> = libs
        .into_iter()
        .map(|lib| {
            let name = lib.file_name().map(|name| name.to_string_lossy().into_owned());
            (lib, format!("dev.acacia.native.{}", name.unwrap_or_default()))
        })
        .collect();
    plan.extend(
        [
            (bundle.tool(Tool::PlayChild), dev_identifier(Tool::PlayChild)),
            (macos_editor_helper_app_path(app), dev_identifier(Tool::Editor)),
            (bundle.tool(Tool::Cli), dev_identifier(Tool::Cli)),
            (bundle.tool(Tool::ImportWorker), dev_identifier(Tool::ImportWorker)),
            (app.to_path_buf(), dev_identifier(Tool::Launcher)),
        ]
        .map(|(path, identifier)| (path, identifier.to_owned())),
    );
    plan
}

/// Seal an installed copy of the dev `.app` with the dev identity, so its
/// bundle signatures cover the real files the copy holds rather than the
/// staged symlinks. A no-op when no identity resolves.
pub(crate) fn seal_dev_app(output: &Path, app: &Path) -> Result<(), BundleError> {
    let Some(signer) = DevSigner::resolve(output)? else {
        return Ok(());
    };
    println!(
        "dev signing: sealing {} with identity {}",
        app.display(),
        signer.identity
    );
    signer.seal_app(app)
}

#[cfg(test)]
#[path = "../tests/dev_bundle/sign/mod.rs"]
mod tests;
