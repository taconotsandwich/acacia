use super::*;

pub(super) fn build_insertion(
    original: &str,
    target: &RawElement,
    position: InsertPosition,
    raw_block: &str,
) -> Result<(usize, String), HtmlSpanError> {
    let bytes = original.as_bytes();
    let target_indent = line_indent(original, &target.open_span).to_string();

    match position {
        InsertPosition::Before => {
            let line_start = line_start_of(bytes, target.open_span.start);
            let block = place_block(raw_block, &target_indent);
            if bytes[line_start..target.open_span.start]
                .iter()
                .all(u8::is_ascii_whitespace)
            {
                Ok((line_start, format!("{block}\n")))
            } else {
                // The target shares its line with preceding markup. Inserting at
                // the line start would escape the target's parent (and can even
                // put the fragment before `<html>` in a minified document).
                // Keep inline markup inline and splice directly before the tag.
                Ok((target.open_span.start, block))
            }
        }
        InsertPosition::After => {
            let block = place_block(raw_block, &target_indent);
            Ok((target.full_span.end, format!("\n{block}")))
        }
        InsertPosition::Into => {
            if target.is_empty {
                return Err(HtmlSpanError::UnlocatableSpan {
                    element: target.id.clone().unwrap_or_default(),
                    span: "children",
                });
            }
            let child_indent = format!("{target_indent}  ");
            let block = place_block(raw_block, &child_indent);
            let close_start = target.inner_span.end;
            let close_line_start = line_start_of(bytes, close_start);
            let close_prefix = &original[close_line_start..close_start];
            if close_prefix.trim().is_empty() && close_line_start < close_start {
                // The closing tag owns its line: slot the child above it.
                Ok((close_line_start, format!("{block}\n")))
            } else {
                // Inline element (e.g. `<panel></panel>`): break it open.
                Ok((close_start, format!("\n{block}\n{target_indent}")))
            }
        }
    }
}

/// The whitespace prefix of the line the tag opens on, or `""` when the line
/// carries other content before the tag.
pub(super) fn line_indent<'a>(original: &'a str, open_span: &Range<usize>) -> &'a str {
    let start = line_start_of(original.as_bytes(), open_span.start);
    let prefix = &original[start..open_span.start];
    if prefix.bytes().all(|byte| byte.is_ascii_whitespace()) {
        prefix
    } else {
        ""
    }
}

pub(super) fn line_start_of(bytes: &[u8], pos: usize) -> usize {
    let mut start = pos;
    while start > 0 && bytes[start - 1] != b'\n' {
        start -= 1;
    }
    start
}

/// Remove the element together with its own line's indentation and trailing
/// newline when it owns a line; otherwise remove only the element's own bytes.
pub(super) fn line_removal_range(
    bytes: &[u8],
    open_span: &Range<usize>,
    full_end: usize,
) -> Range<usize> {
    let line_start = line_start_of(bytes, open_span.start);
    let owns_line = bytes[line_start..open_span.start]
        .iter()
        .all(u8::is_ascii_whitespace);
    if !owns_line {
        return open_span.start..full_end;
    }
    let mut end = full_end;
    if bytes.get(end) == Some(&b'\r') {
        end += 1;
    }
    if bytes.get(end) == Some(&b'\n') {
        end += 1;
    }
    line_start..end
}

/// Re-indent a block so every non-blank line begins with `indent`, after
/// stripping the block's own common leading indentation.
pub(super) fn place_block(fragment: &str, indent: &str) -> String {
    let trimmed = fragment.trim_matches(|c| c == '\n' || c == '\r');
    let dedented = dedent(trimmed);
    let mut out = String::new();
    for (index, line) in dedented.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if !line.trim().is_empty() {
            out.push_str(indent);
            out.push_str(line);
        }
    }
    out
}

pub(super) fn dedent(text: &str) -> String {
    let indent = common_indent(text);
    if indent.is_empty() {
        return text.to_string();
    }
    text.split('\n')
        .map(|line| line.strip_prefix(indent.as_str()).unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn common_indent(text: &str) -> String {
    let mut common: Option<&str> = None;
    for line in text.split('\n') {
        if line.trim().is_empty() {
            continue;
        }
        let ws_len = line.len() - line.trim_start().len();
        let ws = &line[..ws_len];
        common = Some(match common {
            None => ws,
            Some(current) => common_prefix(current, ws),
        });
    }
    common.unwrap_or("").to_string()
}

pub(super) fn common_prefix<'a>(a: &'a str, b: &str) -> &'a str {
    let len = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    &a[..len]
}
