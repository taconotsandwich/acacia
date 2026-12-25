use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_paths::durable_fs::atomic_write;

use crate::{dev_install::remove_dir_if_empty, install_error::InstallError};

pub(crate) const NUGET_SOURCE_NAME: &str = "Acacia";
const NUGET_SDK_PACKAGE_DIR: &str = "acacia.sdk";

/// User-level NuGet configuration file under `home`.
pub(crate) fn user_nuget_config_path(home: &Path) -> PathBuf {
    home.join(".nuget/NuGet/NuGet.Config")
}

/// User-level global NuGet package cache under `home`.
pub(crate) fn user_nuget_packages_dir(home: &Path) -> PathBuf {
    home.join(".nuget/packages")
}

/// Register or update the `Acacia` local NuGet package source in `config_path`,
/// preserving all other sources and sections. Clears any cached `acacia.sdk`
/// package of `sdk_version` under `packages_dir` so updates and slot switches
/// take effect on the next `dotnet` invocation.
pub(crate) fn register_nuget_source(
    config_path: &Path,
    packages_dir: Option<&Path>,
    source_dir: &Path,
    sdk_version: &str,
) -> Result<(), InstallError> {
    let existing = match fs::read_to_string(config_path) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(source) => {
            return Err(InstallError::IO {
                action: "read",
                path: config_path.to_path_buf(),
                source,
            });
        }
    };
    let updated = match existing.as_deref() {
        Some(text) => upsert_source_in_config(text, source_dir)?,
        None => default_nuget_config(source_dir),
    };
    if let Some(parent) = config_path.parent() {
        fs::create_dir_all(parent).map_err(|source| InstallError::IO {
            action: "create",
            path: parent.to_path_buf(),
            source,
        })?;
    }
    atomic_write(config_path, updated.as_bytes()).map_err(|source| InstallError::IO {
        action: "write",
        path: config_path.to_path_buf(),
        source,
    })?;
    if let Some(packages) = packages_dir {
        evict_cached_sdk_package(packages, sdk_version)?;
    }
    Ok(())
}

/// Remove the `Acacia` NuGet package source from `config_path` only when it
/// still points at `expected_source_dir`, and with it every `acacia.sdk` package
/// that NuGet cached under `packages_dir`, which come from no other source. A
/// configuration that is still as `register_nuget_source` created it is removed
/// whole. Returns `Ok(true)` if removed.
pub(crate) fn unregister_nuget_source_if_matching(
    config_path: &Path,
    packages_dir: Option<&Path>,
    expected_source_dir: &Path,
) -> Result<bool, InstallError> {
    let existing = match fs::read_to_string(config_path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(source) => {
            return Err(InstallError::IO {
                action: "read",
                path: config_path.to_path_buf(),
                source,
            });
        }
    };
    let Some(updated) = remove_matching_source_from_config(&existing, expected_source_dir)? else {
        return Ok(false);
    };
    if let Some(packages) = packages_dir {
        remove_cached_sdk(&packages.join(NUGET_SDK_PACKAGE_DIR))?;
        remove_dir_if_empty(packages)?;
    }
    if existing == default_nuget_config(expected_source_dir) {
        fs::remove_file(config_path).map_err(|source| InstallError::IO {
            action: "remove",
            path: config_path.to_path_buf(),
            source,
        })?;
        for directory in config_path.ancestors().skip(1).take(2) {
            remove_dir_if_empty(directory)?;
        }
        return Ok(true);
    }
    atomic_write(config_path, updated.as_bytes()).map_err(|source| InstallError::IO {
        action: "write",
        path: config_path.to_path_buf(),
        source,
    })?;
    Ok(true)
}

fn evict_cached_sdk_package(packages_dir: &Path, sdk_version: &str) -> Result<(), InstallError> {
    remove_cached_sdk(
        &packages_dir
            .join(NUGET_SDK_PACKAGE_DIR)
            .join(sdk_version.to_ascii_lowercase()),
    )
}

fn remove_cached_sdk(dir: &Path) -> Result<(), InstallError> {
    if !dir.exists() {
        return Ok(());
    }
    fs::remove_dir_all(dir).map_err(|source| InstallError::IO {
        action: "remove cached SDK",
        path: dir.to_path_buf(),
        source,
    })
}

fn default_nuget_config(source_dir: &Path) -> String {
    let escaped = xml_escape(&source_dir.to_string_lossy());
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <configuration>\n\
         \x20 <packageSources>\n\
         \x20   <add key=\"nuget.org\" value=\"https://api.nuget.org/v3/index.json\" protocolVersion=\"3\" />\n\
         \x20   <add key=\"{NUGET_SOURCE_NAME}\" value=\"{escaped}\" />\n\
         \x20 </packageSources>\n\
         </configuration>\n"
    )
}

fn upsert_source_in_config(config: &str, source_dir: &Path) -> Result<String, InstallError> {
    let escaped = xml_escape(&source_dir.to_string_lossy());
    let entry = format!("<add key=\"{NUGET_SOURCE_NAME}\" value=\"{escaped}\" />");

    if let Some((body_start, body_end)) = find_package_sources_body(config) {
        let body = &config[body_start..body_end];
        if let Some(matched) = find_source_add_tag(body, NUGET_SOURCE_NAME) {
            let mut out = String::with_capacity(config.len() + entry.len());
            out.push_str(&config[..body_start + matched.tag_start]);
            out.push_str(&entry);
            out.push_str(&config[body_start + matched.tag_end..]);
            return Ok(out);
        }
        let newline = if config.contains("\r\n") { "\r\n" } else { "\n" };
        let prefix = &config[..body_end];
        let insert_at = prefix.rfind('\n').map_or(body_end, |idx| idx + 1);
        let mut out = String::with_capacity(config.len() + entry.len() + 16);
        out.push_str(&config[..insert_at]);
        out.push_str("    ");
        out.push_str(&entry);
        out.push_str(newline);
        out.push_str(&config[insert_at..]);
        return Ok(out);
    }

    if let Some((tag_start, tag_end)) = find_self_closing_package_sources(config) {
        let newline = if config.contains("\r\n") { "\r\n" } else { "\n" };
        let replacement = format!("<packageSources>{newline}    {entry}{newline}  </packageSources>");
        let mut out = String::with_capacity(config.len() + replacement.len());
        out.push_str(&config[..tag_start]);
        out.push_str(&replacement);
        out.push_str(&config[tag_end..]);
        return Ok(out);
    }

    if let Some(close_config) = config.rfind("</configuration>") {
        let newline = if config.contains("\r\n") { "\r\n" } else { "\n" };
        let block = format!("  <packageSources>{newline}    {entry}{newline}  </packageSources>{newline}");
        let mut out = String::with_capacity(config.len() + block.len());
        out.push_str(&config[..close_config]);
        out.push_str(&block);
        out.push_str(&config[close_config..]);
        return Ok(out);
    }

    Err(InstallError::NugetConfigMissingClosingTag)
}

fn remove_matching_source_from_config(
    config: &str,
    expected_source_dir: &Path,
) -> Result<Option<String>, InstallError> {
    let Some((body_start, body_end)) = find_package_sources_body(config) else {
        return Ok(None);
    };
    let body = &config[body_start..body_end];
    let Some(matched) = find_source_add_tag(body, NUGET_SOURCE_NAME) else {
        return Ok(None);
    };
    let actual_path = PathBuf::from(xml_unescape(&matched.value));
    if !paths_match(&actual_path, expected_source_dir) {
        return Ok(None);
    }

    let abs_start = body_start + matched.tag_start;
    let abs_end = body_start + matched.tag_end;
    let (remove_start, remove_end) = expand_to_whole_line(config, abs_start, abs_end);
    let mut out = String::with_capacity(config.len());
    out.push_str(&config[..remove_start]);
    out.push_str(&config[remove_end..]);
    Ok(Some(out))
}

fn paths_match(actual: &Path, expected: &Path) -> bool {
    if actual == expected {
        return true;
    }
    match (fs::canonicalize(actual), fs::canonicalize(expected)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn expand_to_whole_line(text: &str, start: usize, end: usize) -> (usize, usize) {
    let line_start = text[..start].rfind('\n').map_or(0, |idx| idx + 1);
    let before_is_ws = text[line_start..start].chars().all(|c| c == ' ' || c == '\t');
    let line_end = text[end..].find('\n').map_or(text.len(), |rel| end + rel + 1);
    let after_end = if line_end > end && text[..line_end].ends_with('\n') {
        let without_lf = line_end - 1;
        if without_lf > end && text.as_bytes()[without_lf - 1] == b'\r' {
            without_lf - 1
        } else {
            without_lf
        }
    } else {
        line_end
    };
    let after_is_ws = text[end..after_end].chars().all(|c| c == ' ' || c == '\t');
    if before_is_ws && after_is_ws {
        (line_start, line_end)
    } else {
        (start, end)
    }
}

fn find_package_sources_body(config: &str) -> Option<(usize, usize)> {
    let open_start = config.find("<packageSources")?;
    let rest = &config[open_start..];
    let gt = rest.find('>')?;
    if rest[..gt].trim_end().ends_with('/') {
        return None;
    }
    let body_start = open_start + gt + 1;
    let close_rel = config[body_start..].find("</packageSources>")?;
    Some((body_start, body_start + close_rel))
}

fn find_self_closing_package_sources(config: &str) -> Option<(usize, usize)> {
    let open_start = config.find("<packageSources")?;
    let rest = &config[open_start..];
    let gt = rest.find('>')?;
    if rest[..gt].trim_end().ends_with('/') {
        Some((open_start, open_start + gt + 1))
    } else {
        None
    }
}

struct MatchedAddTag {
    tag_start: usize,
    tag_end: usize,
    value: String,
}

fn find_source_add_tag(body: &str, key_name: &str) -> Option<MatchedAddTag> {
    let mut offset = 0;
    while let Some(rel) = body[offset..].find("<add") {
        let tag_start = offset + rel;
        let after_name = tag_start + 4;
        if !body[after_name..].starts_with(char::is_whitespace) {
            offset = after_name;
            continue;
        }
        let gt_rel = body[tag_start..].find('>')?;
        let tag_end = tag_start + gt_rel + 1;
        let tag = &body[tag_start..tag_end];
        if let (Some(key), Some(value)) = (extract_attr(tag, "key"), extract_attr(tag, "value"))
            && xml_unescape(&key).eq_ignore_ascii_case(key_name)
        {
            return Some(MatchedAddTag {
                tag_start,
                tag_end,
                value,
            });
        }
        offset = tag_end;
    }
    None
}

fn extract_attr(tag: &str, attr_name: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let name_bytes = attr_name.as_bytes();
    let mut i = 0;
    while i + name_bytes.len() < bytes.len() {
        if bytes[i..].starts_with(name_bytes) {
            let prev_ok = i > 0 && bytes[i - 1].is_ascii_whitespace();
            let mut j = i + name_bytes.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if prev_ok && j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    let val_start = j + 1;
                    if let Some(val_rel_end) = bytes[val_start..].iter().position(|&b| b == quote) {
                        return Some(tag[val_start..val_start + val_rel_end].to_string());
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn xml_unescape(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
#[path = "tests/nuget_source/mod.rs"]
mod tests;
