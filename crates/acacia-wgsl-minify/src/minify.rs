//! The line-count-preserving WGSL minifier.

/// Minify WGSL source text.
///
/// The transform is deliberately conservative and operates *within lines only*:
///
/// - **Line-count preserving.** The output contains exactly as many lines as the
///   input (i.e. the same number of `\n` bytes). Comment-only and blank lines
///   collapse to empty lines; they are never removed. This keeps
///   `acacia-shader`'s per-file `SourceMap` line numbers valid.
/// - **`//` line comments** are stripped from the first `//` to end of line.
/// - **`/* … */` block comments** are stripped. Block comments nest (as the WGSL
///   spec requires) and may span multiple lines; interior newlines are kept, so
///   a multi-line block comment leaves the same number of (now empty) lines.
/// - **Leading indentation and trailing whitespace** are removed from every line.
/// - **Whitespace between tokens is never collapsed**, so tokens cannot be
///   accidentally joined. Where a block comment sat between two tokens on one
///   line, a single space is left in its place.
///
/// WGSL has no string literals, so comment scanning needs no string-state
/// tracking.
pub fn minify(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    // Block-comment nesting depth, carried across physical lines.
    let mut depth: u32 = 0;

    // `split('\n')` yields exactly `(number of '\n') + 1` parts and joining the
    // transformed parts back with '\n' reproduces the original line structure
    // (including a trailing newline or the lack of one). Since `process_line`
    // never emits a '\n', the line count is preserved by construction.
    let mut first = true;
    for line in input.split('\n') {
        if !first {
            out.push('\n');
        }
        first = false;
        process_line(line, &mut depth, &mut out);
    }
    out
}

/// Transform a single physical line (no trailing `\n`), appending the minified
/// result to `out`. `depth` tracks block-comment nesting across lines.
fn process_line(line: &str, depth: &mut u32, out: &mut String) {
    let start = out.len();
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        if *depth > 0 {
            // Inside a block comment: only comment delimiters matter.
            match c {
                '*' if chars.peek() == Some(&'/') => {
                    chars.next();
                    *depth -= 1;
                    if *depth == 0 {
                        // Leave a separator so `a/*x*/b` becomes `a b`, never `ab`.
                        out.push(' ');
                    }
                }
                '/' if chars.peek() == Some(&'*') => {
                    chars.next();
                    *depth += 1;
                }
                _ => { /* comment body: dropped */ }
            }
        } else {
            match c {
                // Line comment: the rest of this line is comment.
                '/' if chars.peek() == Some(&'/') => break,
                // Block comment opens.
                '/' if chars.peek() == Some(&'*') => {
                    chars.next();
                    *depth += 1;
                }
                _ => out.push(c),
            }
        }
    }

    // Strip trailing whitespace, then leading indentation, from just this line's
    // contribution. Both are insignificant in WGSL and account for most of the
    // saved bytes.
    let line_str = &out[start..];
    let trimmed_len = line_str.trim_end().len();
    out.truncate(start + trimmed_len);
    let leading = out[start..].len() - out[start..].trim_start().len();
    if leading > 0 {
        out.drain(start..start + leading);
    }
}

#[cfg(test)]
#[path = "tests/minify/mod.rs"]
mod tests;
