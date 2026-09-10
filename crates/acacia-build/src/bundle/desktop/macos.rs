#[cfg(target_os = "macos")]
use std::io::Read;
use std::io::{Error, ErrorKind};
use std::path::Path;

#[cfg(target_os = "macos")]
use acacia_fs::{walk_files, WalkOptions};

use crate::bundle::apple::{append_declared_info_plist, xml_escaped};

const REQUIRED_INFO_PLIST_KEYS: [&str; 4] = [
    "CFBundleExecutable",
    "CFBundleIdentifier",
    "CFBundleName",
    "CFBundleVersion",
];

#[cfg(target_os = "macos")]
const CODESIGN_IDENTITY_ENV: &str = "ACACIA_CODESIGN_IDENTITY";

pub(super) fn merge_coreclr_entitlements(
    declared: Option<&Path>,
) -> Result<tempfile::NamedTempFile, std::io::Error> {
    let mut value = match declared {
        Some(path) => plist::Value::from_file(path).map_err(|error| {
            Error::new(
                ErrorKind::InvalidData,
                format!(
                    "failed to read macOS entitlements from {}: {error}",
                    path.display()
                ),
            )
        })?,
        None => plist::Value::Dictionary(plist::Dictionary::new()),
    };
    let dictionary = value.as_dictionary_mut().ok_or_else(|| {
        Error::new(
            ErrorKind::InvalidData,
            "macOS entitlements must contain a property-list dictionary",
        )
    })?;
    for key in acacia_scripting_build::macos::CORECLR_HARDENED_RUNTIME_ENTITLEMENTS {
        match dictionary.get(key) {
            Some(plist::Value::Boolean(true)) => {}
            Some(plist::Value::Boolean(false)) => {
                return Err(Error::new(
                    ErrorKind::InvalidInput,
                    format!("macOS entitlement '{key}' is required by CoreCLR and cannot be false"),
                ));
            }
            Some(_) => {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!("macOS entitlement '{key}' must be a boolean"),
                ));
            }
            None => {
                dictionary.insert(key.to_string(), plist::Value::Boolean(true));
            }
        }
    }

    let mut merged = tempfile::NamedTempFile::new()?;
    value
        .to_writer_xml(merged.as_file_mut())
        .map_err(|error| Error::other(format!("write merged macOS entitlements: {error}")))?;
    Ok(merged)
}

pub(super) fn build_info_plist(
    app_name: &str,
    declared: &std::collections::HashMap<String, toml::Value>,
) -> Result<String, std::io::Error> {
    let name = xml_escaped(app_name);
    let identifier = xml_escaped(&app_name.to_lowercase());
    let mut plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>{name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.acacia.{identifier}</string>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundleVersion</key>
    <string>1.0</string>"#,
    );

    append_declared_info_plist(
        &mut plist,
        declared,
        &REQUIRED_INFO_PLIST_KEYS,
        "bundle.macos.info_plist",
    )?;
    plist.push_str("\n</dict>\n</plist>");
    Ok(plist)
}

#[cfg(target_os = "macos")]
pub(super) fn sign_macos_bundle(
    app_dir: &Path,
    executable: &Path,
    entitlements: Option<&Path>,
    deadline: Option<std::time::Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), crate::BuildError> {
    acacia_process_supervisor::check_cancellation("sign macOS application", deadline, canceled)?;
    if !is_macho(executable)? {
        return Ok(());
    }

    let identity = macos_signing_identity(deadline, canceled)?;
    let mut nested_machos = Vec::new();
    for path in walk_files(app_dir, WalkOptions::default().missing_dir_empty())? {
        acacia_process_supervisor::check_cancellation(
            "inspect macOS signing inputs",
            deadline,
            canceled,
        )?;
        if path != executable && is_macho(&path)? {
            nested_machos.push(path);
        }
    }
    nested_machos.sort_by(|left, right| {
        right
            .components()
            .count()
            .cmp(&left.components().count())
            .then_with(|| left.cmp(right))
    });
    for path in nested_machos {
        codesign(&path, &identity, None, deadline, canceled)?;
    }
    codesign(app_dir, &identity, entitlements, deadline, canceled)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn sign_macos_bundle(
    _app_dir: &Path,
    _executable: &Path,
    _entitlements: Option<&Path>,
    _deadline: Option<std::time::Instant>,
    _canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), crate::BuildError> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn macos_signing_identity(
    deadline: Option<std::time::Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<String, crate::BuildError> {
    if let Ok(configured) = std::env::var(CODESIGN_IDENTITY_ENV) {
        let configured = configured.trim();
        if !configured.is_empty() {
            return Ok(configured.to_string());
        }
    }

    let output = acacia_process_supervisor::run_captured(
        std::process::Command::new("security").args(["find-identity", "-v", "-p", "codesigning"]),
        "resolve macOS signing identity",
        deadline,
        canceled,
    )?;
    if !output.status.success() {
        return Ok("-".to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| {
            let (_, quoted) = line.split_once('"')?;
            let (identity, _) = quoted.split_once('"')?;
            (!identity.is_empty()).then(|| identity.to_string())
        })
        .unwrap_or_else(|| "-".to_string()))
}

#[cfg(target_os = "macos")]
fn codesign(
    target: &Path,
    identity: &str,
    entitlements: Option<&Path>,
    deadline: Option<std::time::Instant>,
    canceled: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), crate::BuildError> {
    let mut command = std::process::Command::new("codesign");
    command.args(["--force", "--sign", identity]);
    if identity == "-" {
        command.arg("--timestamp=none");
    } else {
        command.args(["--options", "runtime", "--timestamp"]);
    }
    if let Some(entitlements) = entitlements {
        command.arg("--entitlements").arg(entitlements);
    }
    let output = acacia_process_supervisor::run_captured(
        command.arg(target),
        &format!("sign {}", target.display()),
        deadline,
        canceled,
    )?;
    if output.status.success() {
        return Ok(());
    }

    Err(Error::other(format!(
        "codesign failed for {}: {}",
        target.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    ))
    .into())
}

#[cfg(target_os = "macos")]
fn is_macho(path: &Path) -> Result<bool, std::io::Error> {
    let mut file = std::fs::File::open(path)?;
    let mut magic = [0u8; 4];
    match file.read_exact(&mut magic) {
        Ok(()) => Ok(is_macho_magic(magic)),
        Err(err) if err.kind() == ErrorKind::UnexpectedEof => Ok(false),
        Err(err) => Err(err),
    }
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn is_macho_magic(magic: [u8; 4]) -> bool {
    matches!(
        magic,
        [0xFE, 0xED, 0xFA, 0xCE]
            | [0xCE, 0xFA, 0xED, 0xFE]
            | [0xFE, 0xED, 0xFA, 0xCF]
            | [0xCF, 0xFA, 0xED, 0xFE]
            | [0xCA, 0xFE, 0xBA, 0xBE]
            | [0xBE, 0xBA, 0xFE, 0xCA]
            | [0xCA, 0xFE, 0xBA, 0xBF]
            | [0xBF, 0xBA, 0xFE, 0xCA]
    )
}
