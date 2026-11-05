//! Doc text is Markdown written to stand alone, so it needs fitting to the page
//! it lands on. Everything here leaves fenced code as it found it.

use std::collections::HashSet;

/// A line of doc text, by what it means to Markdown.
enum Line<'a> {
    Prose(&'a str),
    /// A fence's opening line, split around its info string.
    Open {
        fence: &'a str,
        info: &'a str,
    },
    Code(&'a str),
    Close(&'a str),
}

/// Fences may be indented past Markdown's three spaces, because a list item's
/// content sits further in.
fn opening_fence(line: &str) -> Option<(char, usize, &str, &str)> {
    let marker = line
        .trim_start()
        .chars()
        .next()
        .filter(|c| "`~".contains(*c))?;
    let indent = line.len() - line.trim_start().len();
    let length = line[indent..].chars().take_while(|c| *c == marker).count();
    let (fence, info) = line.split_at(indent + length);
    // A backtick after the fence makes the line an inline code span.
    (length >= 3 && !(marker == '`' && info.contains('`'))).then_some((marker, length, fence, info))
}

fn closes(line: &str, marker: char, length: usize) -> bool {
    let line = line.trim();
    line.len() >= length && line.chars().all(|c| c == marker)
}

fn classify(docs: &str) -> Vec<Line<'_>> {
    let mut open = None;
    docs.lines()
        .map(|line| match open {
            Some((marker, length)) if closes(line, marker, length) => {
                open = None;
                Line::Close(line)
            }
            Some(_) => Line::Code(line),
            None => match opening_fence(line) {
                Some((marker, length, fence, info)) => {
                    open = Some((marker, length));
                    Line::Open { fence, info }
                }
                None => Line::Prose(line),
            },
        })
        .collect()
}

/// Moves doc headings under `parent`, the level of the heading the text sits
/// below, so a doc's `#` never competes with the page's own title.
pub(super) fn shift_headings(docs: &str, parent: usize) -> String {
    let mut shifted = Vec::new();
    for line in classify(docs) {
        shifted.push(match line {
            Line::Prose(line) => shift_heading(line, parent),
            Line::Open { fence, info } => format!("{fence}{info}"),
            Line::Code(line) | Line::Close(line) => line.to_string(),
        });
    }
    shifted.join("\n")
}

fn shift_heading(line: &str, parent: usize) -> String {
    let text = line.trim_start();
    let level = text.chars().take_while(|c| *c == '#').count();
    let rest = &text[level..];
    let is_heading = (1..=6).contains(&level)
        && line.len() - text.len() <= 3
        && (rest.is_empty() || rest.starts_with(' '));
    if is_heading {
        format!("{}{rest}", "#".repeat((level + parent).min(6)))
    } else {
        line.to_string()
    }
}

/// Whether a fence's info string means Rust to rustdoc, which reads an unlabeled
/// fence and one carrying only test attributes as Rust.
fn is_rust_fence(info: &str) -> bool {
    info.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|token| !token.is_empty())
        .all(|token| {
            matches!(
                token,
                "rust"
                    | "ignore"
                    | "no_run"
                    | "should_panic"
                    | "compile_fail"
                    | "standalone_crate"
                    | "test_harness"
            ) || token.starts_with("edition")
                || token.starts_with("ignore-")
        })
}

/// Labels rustdoc's Rust fences as `rust`, and drops the lines it hides.
pub(super) fn normalize_rust_fences(docs: &str) -> String {
    let mut kept = Vec::new();
    let mut in_rust = false;
    for line in classify(docs) {
        match line {
            Line::Open { fence, info } => {
                in_rust = is_rust_fence(info);
                kept.push(if in_rust {
                    format!("{fence}rust")
                } else {
                    format!("{fence}{info}")
                });
            }
            Line::Code(line) if in_rust && is_hidden(line) => {}
            Line::Prose(line) | Line::Code(line) | Line::Close(line) => {
                kept.push(line.to_string());
            }
        }
    }
    kept.join("\n")
}

fn is_hidden(line: &str) -> bool {
    let line = line.trim();
    line == "#" || line.starts_with("# ")
}

/// What a doc link turned out to point at.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum LinkTarget {
    Url(String),
    /// Something with no page here: shown as text, never as a dead link.
    Plain,
}

/// Rewrites intra-doc links, in all the forms Markdown has for them. `resolve`
/// takes a link's key and answers for the keys that are doc links: any other
/// link, such as one to a web page, is left as written. Fenced code is skipped.
pub(super) fn rewrite_links(docs: &str, resolve: &dyn Fn(&str) -> Option<LinkTarget>) -> String {
    let lines = classify(docs);
    // A definition with nowhere to point goes away, and takes its label with it.
    let dropped: HashSet<&str> = lines
        .iter()
        .filter_map(|line| match line {
            Line::Prose(line) => reference_definition(line),
            _ => None,
        })
        .filter(|(_, key)| resolve(key) == Some(LinkTarget::Plain))
        .map(|(label, _)| label)
        .collect();
    let resolve = |key: &str| {
        if dropped.contains(key) {
            Some(LinkTarget::Plain)
        } else {
            resolve(key)
        }
    };
    let mut rewritten = Vec::new();
    // A code span may run across lines, so a paragraph's lines are read as one.
    let mut paragraph = Vec::new();
    for line in lines {
        match line {
            Line::Prose(text) if is_paragraph_text(text) => paragraph.push(text),
            line => {
                end_paragraph(&mut paragraph, &mut rewritten, &resolve);
                rewritten.extend(rewrite_other_line(line, &resolve));
            }
        }
    }
    end_paragraph(&mut paragraph, &mut rewritten, &resolve);
    rewritten.join("\n")
}

fn is_paragraph_text(line: &str) -> bool {
    !line.trim().is_empty() && reference_definition(line).is_none()
}

fn end_paragraph(
    paragraph: &mut Vec<&str>,
    rewritten: &mut Vec<String>,
    resolve: &dyn Fn(&str) -> Option<LinkTarget>,
) {
    if !paragraph.is_empty() {
        rewritten.push(rewrite_text(&paragraph.join("\n"), resolve));
        paragraph.clear();
    }
}

/// `None` when the line was a reference definition with nowhere to point.
fn rewrite_other_line(line: Line, resolve: &dyn Fn(&str) -> Option<LinkTarget>) -> Option<String> {
    match line {
        Line::Prose(text) => {
            let Some((label, key)) = reference_definition(text) else {
                return Some(text.to_string());
            };
            match resolve(key) {
                Some(LinkTarget::Url(url)) => Some(format!("[{label}]: {url}")),
                Some(LinkTarget::Plain) => None,
                None => Some(text.to_string()),
            }
        }
        Line::Open { fence, info } => Some(format!("{fence}{info}")),
        Line::Code(text) | Line::Close(text) => Some(text.to_string()),
    }
}

fn rewrite_text(text: &str, resolve: &dyn Fn(&str) -> Option<LinkTarget>) -> String {
    let mut output = String::new();
    let mut rest = text;
    while let Some(start) = next_link_start(rest) {
        output.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(link) = parse_link(rest) else {
            output.push('[');
            rest = &rest[1..];
            continue;
        };
        match resolve(link.key) {
            Some(LinkTarget::Url(url)) => {
                output.push_str(&format!("[{}]({url})", link.text));
            }
            Some(LinkTarget::Plain) => output.push_str(&plain_text(&link)),
            None => output.push_str(&rest[..link.length]),
        }
        rest = &rest[link.length..];
    }
    output.push_str(rest);
    output
}

/// `[label]: key`, the Markdown line that gives a label its target.
fn reference_definition(line: &str) -> Option<(&str, &str)> {
    let (label, key) = line.trim_start().strip_prefix('[')?.split_once("]:")?;
    let key = key.trim();
    (!key.is_empty() && !key.contains(' ')).then_some((label, key))
}

/// The next `[` that is not escaped and not inside a code span.
fn next_link_start(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'[' => return Some(at),
            b'\\' => at += 2,
            b'`' => at = after_code_span(text, at),
            _ => at += 1,
        }
    }
    None
}

/// Past the code span starting at `start`, or past its opening backticks when
/// nothing closes it.
fn after_code_span(text: &str, start: usize) -> usize {
    let run = text[start..].bytes().take_while(|b| *b == b'`').count();
    let fence = &text[start..start + run];
    let mut search = start + run;
    while let Some(found) = text[search..].find(fence) {
        let at = search + found;
        let length = text[at..].bytes().take_while(|b| *b == b'`').count();
        if length == run {
            return at + run;
        }
        search = at + length;
    }
    start + run
}

struct ParsedLink<'a> {
    text: &'a str,
    key: &'a str,
    /// The bytes it takes up in the line.
    length: usize,
    /// Written as `[text]`, so its text is its key.
    shortcut: bool,
}

fn parse_link(text: &str) -> Option<ParsedLink<'_>> {
    let close = closing_bracket(text)?;
    let label = &text[1..close];
    let after = &text[close + 1..];
    if let Some(inner) = after.strip_prefix('(') {
        let end = closing_paren(inner)?;
        return Some(ParsedLink {
            text: label,
            key: &inner[..end],
            length: close + 2 + end + 1,
            shortcut: false,
        });
    }
    if let Some(inner) = after.strip_prefix('[') {
        let end = inner.find(']')?;
        let key = if end == 0 { label } else { &inner[..end] };
        return Some(ParsedLink {
            text: label,
            key,
            length: close + 2 + end + 1,
            shortcut: end == 0,
        });
    }
    Some(ParsedLink {
        text: label,
        key: label,
        length: close + 1,
        shortcut: true,
    })
}

/// `text` starts at a `[`. A `]` inside a code span does not close it.
fn closing_bracket(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = 1;
    while at < bytes.len() {
        match bytes[at] {
            b']' => return Some(at),
            b'[' => return None,
            b'\\' => at += 2,
            b'`' => at = after_code_span(text, at),
            _ => at += 1,
        }
    }
    None
}

/// `foo()` as a link target has parentheses of its own.
fn closing_paren(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' if depth == 0 => return Some(at),
            b')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// A shortcut's text is a name, so it reads as code. Other text is the author's
/// own words and stays as written.
fn plain_text(link: &ParsedLink) -> String {
    if link.shortcut && !link.text.contains('`') {
        format!("`{}`", link.text)
    } else {
        link.text.to_string()
    }
}

#[cfg(test)]
#[path = "../tests/docs/markdown/mod.rs"]
mod tests;
