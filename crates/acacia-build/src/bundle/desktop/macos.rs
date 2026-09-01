#[cfg(target_os = "macos")]
use std::io::Read;
use std::io::{Error, ErrorKind};
use std::path::Path;

#[cfg(target_os = "macos")]
use acacia_fs::{walk_files, WalkOptions};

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

    let mut keys = declared
        .keys()
        .filter(|key| !REQUIRED_INFO_PLIST_KEYS.contains(&key.as_str()))
        .collect::<Vec<_>>();
    keys.sort_unstable();
    for key in keys {
        plist.push_str("\n    <key>");
        push_xml_escaped(&mut plist, key);
        plist.push_str("</key>\n");
        append_plist_value(&mut plist, &declared[key], 1)?;
    }
    plist.push_str("\n</dict>\n</plist>");
    Ok(plist)
}

fn append_plist_value(
    output: &mut String,
    value: &toml::Value,
    indentation: usize,
) -> Result<(), std::io::Error> {
    let indent = "    ".repeat(indentation);
    match value {
        toml::Value::String(value) => {
            output.push_str(&indent);
            output.push_str("<string>");
            push_xml_escaped(output, value);
            output.push_str("</string>");
        }
        toml::Value::Integer(value) => {
            output.push_str(&format!("{indent}<integer>{value}</integer>"));
        }
        toml::Value::Float(value) if value.is_finite() => {
            output.push_str(&format!("{indent}<real>{value}</real>"));
        }
        toml::Value::Float(_) => {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "bundle.macos.info_plist cannot contain a non-finite real value",
            ));
        }
        toml::Value::Boolean(true) => output.push_str(&format!("{indent}<true/>")),
        toml::Value::Boolean(false) => output.push_str(&format!("{indent}<false/>")),
        toml::Value::Datetime(value) => {
            output.push_str(&indent);
            output.push_str("<string>");
            push_xml_escaped(output, &value.to_string());
            output.push_str("</string>");
        }
        toml::Value::Array(values) if values.is_empty() => {
            output.push_str(&format!("{indent}<array/>"));
        }
        toml::Value::Array(values) => {
            output.push_str(&format!("{indent}<array>"));
            for value in values {
                output.push('\n');
                append_plist_value(output, value, indentation + 1)?;
            }
            output.push('\n');
            output.push_str(&indent);
            output.push_str("</array>");
        }
        toml::Value::Table(values) if values.is_empty() => {
            output.push_str(&format!("{indent}<dict/>"));
        }
        toml::Value::Table(values) => {
            output.push_str(&format!("{indent}<dict>"));
            let mut keys = values.keys().collect::<Vec<_>>();
            keys.sort_unstable();
            for key in keys {
                output.push('\n');
                output.push_str(&"    ".repeat(indentation + 1));
                output.push_str("<key>");
                push_xml_escaped(output, key);
                output.push_str("</key>\n");
                append_plist_value(output, &values[key], indentation + 1)?;
            }
            output.push('\n');
            output.push_str(&indent);
            output.push_str("</dict>");
        }
    }
    Ok(())
}

fn xml_escaped(value: &str) -> String {
    let mut escaped = String::new();
    push_xml_escaped(&mut escaped, value);
    escaped
}

fn push_xml_escaped(output: &mut String, value: &str) {
    for character in value.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '\'' => output.push_str("&apos;"),
            '"' => output.push_str("&quot;"),
            _ => output.push(character),
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn sign_macos_bundle(
    app_dir: &Path,
    executable: &Path,
    entitlements: Option<&Path>,
) -> Result<(), std::io::Error> {
    if !is_macho(executable)? {
        return Ok(());
    }

    let identity = macos_signing_identity();
    let mut nested_machos = Vec::new();
    for path in walk_files(app_dir, WalkOptions::default().missing_dir_empty())? {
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
        codesign(&path, &identity, None)?;
    }
    codesign(app_dir, &identity, entitlements)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn sign_macos_bundle(
    _app_dir: &Path,
    _executable: &Path,
    _entitlements: Option<&Path>,
) -> Result<(), std::io::Error> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn macos_signing_identity() -> String {
    if let Ok(configured) = std::env::var(CODESIGN_IDENTITY_ENV) {
        let configured = configured.trim();
        if !configured.is_empty() {
            return configured.to_string();
        }
    }

    let output = match std::process::Command::new("security")
        .args(["find-identity", "-v", "-p", "codesigning"])
        .output()
    {
        Ok(output) if output.status.success() => output,
        _ => return "-".to_string(),
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| {
            let (_, quoted) = line.split_once('"')?;
            let (identity, _) = quoted.split_once('"')?;
            (!identity.is_empty()).then(|| identity.to_string())
        })
        .unwrap_or_else(|| "-".to_string())
}

#[cfg(target_os = "macos")]
fn codesign(
    target: &Path,
    identity: &str,
    entitlements: Option<&Path>,
) -> Result<(), std::io::Error> {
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
    let output = command.arg(target).output()?;
    if output.status.success() {
        return Ok(());
    }

    Err(Error::other(format!(
        "codesign failed for {}: {}",
        target.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    )))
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
