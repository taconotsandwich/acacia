//! Doc text is Markdown written to stand alone, so it needs fitting to the page
//! it lands on. Everything here leaves fenced code as it found it.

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

#[cfg(test)]
#[path = "../tests/docs/markdown/mod.rs"]
mod tests;
