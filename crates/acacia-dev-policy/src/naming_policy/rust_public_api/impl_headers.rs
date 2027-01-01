//! Reads the headers of `impl` blocks in `cargo-public-api` listings.

use super::last_type_ident;

pub(in crate::naming_policy) fn inherent_impl_type_ident(line: &str) -> Option<String> {
    let after_impl = strip_impl_header_prefix(line)?;
    let head = after_impl.split(" where ").next().unwrap_or(after_impl).trim();
    last_type_ident(head)
}

pub(in crate::naming_policy) fn impl_self_type_ident(line: &str) -> Option<String> {
    let after_for = split_top_level_for(line)?;
    let head = after_for.split(" where ").next().unwrap_or(after_for).trim();
    last_type_ident(head)
}

pub(in crate::naming_policy) fn strip_impl_header_prefix(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("unsafe impl").or_else(|| line.strip_prefix("impl"))?;
    let rest = rest.trim_start();
    if let Some(after_open) = rest.strip_prefix('<') {
        let mut depth = 1usize;
        for (idx, ch) in after_open.char_indices() {
            match ch {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(after_open[idx + 1..].trim_start());
                    }
                }
                _ => {}
            }
        }
        None
    } else {
        Some(rest)
    }
}

pub(in crate::naming_policy) fn split_top_level_for(line: &str) -> Option<&str> {
    let mut depth = 0usize;
    let bytes = line.as_bytes();
    for (idx, &byte) in bytes.iter().enumerate() {
        match byte {
            b'<' | b'(' | b'[' => depth += 1,
            b'>' | b')' | b']' => depth = depth.saturating_sub(1),
            b' ' if depth == 0 && line[idx..].starts_with(" for ") => {
                return Some(line[idx + 5..].trim());
            }
            _ => {}
        }
    }
    None
}
