//! Canonical dotted/indexed inspector and data field path segments.

/// One step in a dotted/indexed field path such as `waypoints[2].speed` or
/// `settings.points[0][1]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldPathSeg {
    Key(String),
    Index(usize),
}

/// Parse a field path such as `waypoints[2].speed` or `settings.points[0][1]`
/// into segments. A path must start with a trimmed field key (`[0]` and `.x`
/// are rejected), keys cannot be empty or contain `]`, and `[idx]` must follow a
/// key or another `[idx]`. Returns `None` on malformed syntax.
pub fn parse_field_path(path: &str) -> Option<Vec<FieldPathSeg>> {
    let mut rest = path;
    let mut segments = Vec::new();
    loop {
        let end = rest.find(['.', '[']).unwrap_or(rest.len());
        let key = &rest[..end];
        if key.is_empty() || key.trim() != key || key.contains(']') {
            return None;
        }
        segments.push(FieldPathSeg::Key(key.to_string()));
        rest = &rest[end..];
        while let Some(indexed) = rest.strip_prefix('[') {
            let close = indexed.find(']')?;
            let index = indexed[..close].trim().parse::<usize>().ok()?;
            segments.push(FieldPathSeg::Index(index));
            rest = &indexed[close + 1..];
        }
        if rest.is_empty() {
            return Some(segments);
        }
        rest = rest.strip_prefix('.')?;
    }
}

/// Render `segments` in the syntax [`parse_field_path`] reads.
pub fn format_field_path(segments: &[FieldPathSeg]) -> String {
    let mut path = String::new();
    for segment in segments {
        match segment {
            FieldPathSeg::Key(key) => {
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str(key);
            }
            FieldPathSeg::Index(index) => path.push_str(&format!("[{index}]")),
        }
    }
    path
}

#[cfg(test)]
#[path = "tests/field_path.rs"]
mod tests;
