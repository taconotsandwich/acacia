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
mod tests {
    use super::minify;

    /// Number of lines as seen by `str::split('\n')` (i.e. `\n` count + 1).
    fn line_count(s: &str) -> usize {
        s.split('\n').count()
    }

    #[test]
    fn preserves_line_count_on_representative_source() {
        let src = "// header comment\n\
                   #import \"constants.wgsl\"\n\
                   \n\
                   fn f(x: f32) -> f32 {\n\
                   \x20   return x * 2.0; // scale\n\
                   }\n";
        let out = minify(src);
        assert_eq!(line_count(&out), line_count(src));
    }

    #[test]
    fn strips_line_comments_and_indentation() {
        let src = "    let x = 1; // trailing\n// whole line\n        return x;\n";
        let out = minify(src);
        assert_eq!(out, "let x = 1;\n\nreturn x;\n");
        assert_eq!(line_count(&out), line_count(src));
    }

    #[test]
    fn comment_only_lines_become_empty_not_deleted() {
        let src = "// a\n// b\n// c\n";
        let out = minify(src);
        assert_eq!(out, "\n\n\n");
        assert_eq!(line_count(&out), 4);
    }

    #[test]
    fn multi_line_block_comment_keeps_newlines() {
        let src = "code_a /* start\nmiddle\nend */ code_b\n";
        let out = minify(src);
        assert_eq!(out, "code_a\n\ncode_b\n");
        assert_eq!(line_count(&out), line_count(src));
    }

    #[test]
    fn inline_block_comment_does_not_join_tokens() {
        let src = "let/*c*/y = 1;\n";
        let out = minify(src);
        assert_eq!(out, "let y = 1;\n");
    }

    #[test]
    fn nested_block_comments() {
        // WGSL block comments nest: the whole thing is one comment.
        let src = "/* a /* b */ c */ keep\n";
        let out = minify(src);
        assert_eq!(out, "keep\n");
    }

    #[test]
    fn line_comment_marker_inside_block_comment_is_ignored() {
        let src = "/* // not a line comment */ tail\n";
        let out = minify(src);
        assert_eq!(out, "tail\n");
    }

    #[test]
    fn block_comment_marker_inside_line_comment_is_ignored() {
        // The `/*` here is inside a `//` comment and must not open a block that
        // would swallow the following line.
        let src = "keep // /* not opened\nnext_line\n";
        let out = minify(src);
        assert_eq!(out, "keep\nnext_line\n");
        assert_eq!(line_count(&out), line_count(src));
    }

    #[test]
    fn empty_file() {
        assert_eq!(minify(""), "");
        assert_eq!(line_count(&minify("")), 1);
    }

    #[test]
    fn file_with_no_trailing_newline() {
        let src = "let a = 1;\nlet b = 2;";
        let out = minify(src);
        assert_eq!(out, "let a = 1;\nlet b = 2;");
        assert_eq!(line_count(&out), line_count(src));
    }

    #[test]
    fn blank_and_whitespace_only_lines_stay_as_lines() {
        let src = "a\n   \n\t\nb\n";
        let out = minify(src);
        assert_eq!(out, "a\n\n\nb\n");
        assert_eq!(line_count(&out), line_count(src));
    }

    #[test]
    fn unterminated_block_comment_runs_to_eof() {
        let src = "keep /* dangling\nstill comment\n";
        let out = minify(src);
        assert_eq!(out, "keep\n\n");
        assert_eq!(line_count(&out), line_count(src));
    }

    #[test]
    fn lone_slash_is_preserved() {
        let src = "let x = a / b;\n";
        assert_eq!(minify(src), "let x = a / b;\n");
    }

    #[test]
    fn interior_whitespace_between_tokens_is_kept() {
        let src = "let  x   =    1;\n";
        // Only leading/trailing is touched; interior runs are left alone.
        assert_eq!(minify(src), "let  x   =    1;\n");
    }

    #[test]
    fn crlf_endings_reduce_to_lf_without_changing_line_count() {
        let src = "let a = 1;\r\nlet b = 2;\r\n";
        let out = minify(src);
        // Trailing-whitespace stripping removes the '\r'; newline count holds.
        assert_eq!(out, "let a = 1;\nlet b = 2;\n");
        assert_eq!(line_count(&out), line_count(src));
    }

    #[test]
    fn output_is_idempotent() {
        let src = "  // c\nfn f() { /* x */ return; }\n\n  let y = 2;\n";
        let once = minify(src);
        let twice = minify(&once);
        assert_eq!(once, twice);
    }
}
