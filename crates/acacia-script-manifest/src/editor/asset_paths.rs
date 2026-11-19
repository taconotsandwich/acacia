/// The scheme of an asset an engine package's editor embeds.
pub const PACKAGE_SCHEME: &str = "package://";

/// The package and the path within it that `uri` names, when it is a
/// `package://<package>/<path>` asset.
pub fn package_asset_path(uri: &str) -> Option<(&str, &str)> {
    if package_asset_path_error(uri).is_some() {
        return None;
    }
    uri.strip_prefix(PACKAGE_SCHEME)?.split_once('/')
}

/// Why `icon` names neither a project asset nor an asset a package editor
/// embeds, or `None` when it names one. Whether the asset exists is checked
/// when the editor loads the declarations.
pub fn tool_icon_error(icon: &str) -> Option<&'static str> {
    if icon.starts_with(PACKAGE_SCHEME) {
        package_asset_path_error(icon)
    } else {
        project_asset_path_error(icon)
    }
}

/// Why `uri` is not a package asset path (`package://`, a package id of
/// lowercase letters, digits and `-`, then one or more segments, forward
/// slashes, no `.` or `..`), or `None` when it is one.
fn package_asset_path_error(uri: &str) -> Option<&'static str> {
    if let Some(error) = text_error(uri) {
        return Some(error);
    }
    let Some(rest) = uri.strip_prefix(PACKAGE_SCHEME) else {
        return Some("it must start with package://");
    };
    let Some((package, path)) = rest.split_once('/') else {
        return Some("it must name a package, then a file in it");
    };
    if package.is_empty()
        || !package
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Some("its package id must be lowercase letters, digits and -");
    }
    segments_error(path)
}

/// Why `path` is not a project asset path (`assets/` then one or more
/// segments, forward slashes, no `.` or `..`), or `None` when it is one. A
/// script icon follows the same rule.
fn project_asset_path_error(path: &str) -> Option<&'static str> {
    if let Some(error) = text_error(path) {
        return Some(error);
    }
    let Some(rest) = path.strip_prefix("assets/") else {
        return Some("it must start with assets/");
    };
    segments_error(rest)
}

fn text_error(path: &str) -> Option<&'static str> {
    if path
        .chars()
        .any(|c| (c.is_whitespace() && c != ' ') || c.is_control())
        || path.trim() != path
    {
        return Some("it has padding or control characters");
    }
    if path.contains('\\') {
        return Some("it must use forward slashes");
    }
    None
}

fn segments_error(path: &str) -> Option<&'static str> {
    if path
        .split('/')
        .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Some("it must name a file without empty, . or .. segments");
    }
    None
}
