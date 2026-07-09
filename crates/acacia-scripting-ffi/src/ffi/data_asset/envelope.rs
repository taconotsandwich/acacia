/// Strip the `type = "..."` line from a TOML string, leaving the rest for
/// direct parsing as an InputConfig.
#[cfg(any(feature = "acacia-input", test))]
pub(crate) fn strip_type_line(toml: &str) -> String {
    // Remove only the root-level `type = "..."` envelope line (the asset type the catalog
    // dispatches on). A TOML table header ends the root section: per-table `type = "..."`
    // fields below it -- e.g. an input action's `type = "Vector2"` -- are real config data
    // and must be preserved for the downstream parser.
    let mut in_tables = false;
    let mut stripped = false;
    toml.lines()
        .filter(|line| {
            let t = line.trim();
            if t.starts_with('[') {
                in_tables = true;
            }
            if !in_tables
                && !stripped
                && t.starts_with("type")
                && t.contains('=')
                && t.contains('"')
            {
                stripped = true;
                return false;
            }
            true
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn extract_type_name(toml: &str) -> Option<String> {
    for line in toml.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("type") {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim();
                if rest.starts_with('"') && rest.ends_with('"') && rest.len() >= 2 {
                    return Some(rest[1..rest.len() - 1].to_owned());
                }
            }
        }
    }
    None
}
