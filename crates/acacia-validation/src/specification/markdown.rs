use std::{
    collections::BTreeMap,
    path::{Component, Path},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParsedCandidate {
    pub(super) anchor: String,
    pub(super) claim: String,
    pub(super) normalized_claim: String,
    pub(super) heading_path: Vec<String>,
    pub(super) line_start: usize,
    pub(super) line_end: usize,
}

pub(super) fn parse_candidates(document: &Path, source: &str) -> Vec<ParsedCandidate> {
    let lines = source.lines().collect::<Vec<_>>();
    let mut parser = MarkdownParser {
        document: normalized_document_path(document),
        lines: &lines,
        headings: Vec::new(),
        body: Vec::new(),
        candidates: Vec::new(),
        anchor_occurrences: BTreeMap::new(),
        in_fence: None,
    };
    parser.parse();
    parser.candidates
}

struct MarkdownParser<'a> {
    document: String,
    lines: &'a [&'a str],
    headings: Vec<(usize, String)>,
    body: Vec<(usize, &'a str)>,
    candidates: Vec<ParsedCandidate>,
    anchor_occurrences: BTreeMap<String, usize>,
    in_fence: Option<(char, usize)>,
}

impl MarkdownParser<'_> {
    fn parse(&mut self) {
        let mut index = 0;
        while index < self.lines.len() {
            let line = self.lines[index];
            if let Some(fence) = fence_marker(line) {
                self.update_fence(fence);
                self.body.push((index + 1, line));
                index += 1;
                continue;
            }

            if self.in_fence.is_none() {
                if let Some((level, heading)) = atx_heading(line) {
                    self.flush_body();
                    self.set_heading(level, &heading);
                    index += 1;
                    continue;
                }
                if let Some(level) = self
                    .lines
                    .get(index + 1)
                    .and_then(|underline| setext_level(underline))
                    .filter(|_| !line.trim().is_empty())
                {
                    self.flush_body();
                    self.set_heading(level, line);
                    index += 2;
                    continue;
                }
            }

            self.body.push((index + 1, line));
            index += 1;
        }
        self.flush_body();
    }

    fn update_fence(&mut self, marker: (char, usize)) {
        match self.in_fence {
            Some(open) if open.0 == marker.0 && marker.1 >= open.1 => self.in_fence = None,
            None => self.in_fence = Some(marker),
            Some(_) => {}
        }
    }

    fn set_heading(&mut self, level: usize, heading: &str) {
        self.headings.truncate(
            self.headings
                .partition_point(|(current, _)| *current < level),
        );
        let normalized = normalize_heading(heading);
        self.headings.push((
            level,
            if normalized.is_empty() {
                "untitled".to_owned()
            } else {
                normalized
            },
        ));
    }

    fn flush_body(&mut self) {
        let Some(first) = self
            .body
            .iter()
            .position(|(_, line)| !line.trim().is_empty())
        else {
            self.body.clear();
            return;
        };
        let last = self
            .body
            .iter()
            .rposition(|(_, line)| !line.trim().is_empty())
            .expect("a first non-empty body line has a last non-empty body line");
        let body = &self.body[first..=last];
        let claim = body
            .iter()
            .map(|(_, line)| *line)
            .collect::<Vec<_>>()
            .join("\n");
        let normalized_claim = normalize_claim(&claim);
        if normalized_claim.is_empty() {
            self.body.clear();
            return;
        }

        let heading_path = self
            .headings
            .iter()
            .map(|(_, heading)| heading.clone())
            .collect::<Vec<_>>();
        let structural_path = if heading_path.is_empty() {
            "<preamble>".to_owned()
        } else {
            heading_path.join("/")
        };
        let occurrence = self
            .anchor_occurrences
            .entry(structural_path.clone())
            .or_default();
        let anchor = format!("{}\0{}\0{}", self.document, structural_path, *occurrence);
        *occurrence += 1;

        self.candidates.push(ParsedCandidate {
            anchor,
            claim,
            normalized_claim,
            heading_path,
            line_start: body[0].0,
            line_end: body[body.len() - 1].0,
        });
        self.body.clear();
    }
}

fn atx_heading(line: &str) -> Option<(usize, String)> {
    let trimmed = line.trim_start();
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let level = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let remainder = &trimmed[level..];
    if !remainder.is_empty() && !remainder.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let heading = remainder.trim();
    let heading = heading.strip_suffix('#').map_or(heading, |without_last| {
        without_last.trim_end_matches('#').trim_end()
    });
    Some((level, heading.to_owned()))
}

fn setext_level(line: &str) -> Option<usize> {
    let compact = line.trim();
    if compact.len() < 3 {
        return None;
    }
    if compact.bytes().all(|byte| byte == b'=') {
        Some(1)
    } else if compact.bytes().all(|byte| byte == b'-') {
        Some(2)
    } else {
        None
    }
}

fn fence_marker(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let marker = trimmed.chars().next()?;
    if !matches!(marker, '`' | '~') {
        return None;
    }
    let count = trimmed
        .chars()
        .take_while(|current| *current == marker)
        .count();
    (count >= 3).then_some((marker, count))
}

fn normalize_heading(value: &str) -> String {
    let mut normalized = String::new();
    let mut needs_space = false;
    for character in value.chars() {
        if character.is_alphanumeric() {
            if needs_space && !normalized.is_empty() {
                normalized.push(' ');
            }
            normalized.extend(character.to_lowercase());
            needs_space = false;
        } else {
            needs_space = true;
        }
    }
    normalized
}

fn normalize_claim(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalized_document_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
            Component::ParentDir => Some("..".to_owned()),
            Component::CurDir => None,
            Component::RootDir | Component::Prefix(_) => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}
