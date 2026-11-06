use super::command_analysis::{PendingViolation, terminal_name};

pub(super) struct FunctionLocation {
    pub(super) name: String,
    pub(super) declaration_line: usize,
    terminals: Vec<TerminalLocation>,
}

struct TerminalLocation {
    terminal: &'static str,
    line: usize,
}

#[derive(Clone)]
enum SourceTokenKind {
    Ident(String),
    Dot,
    OpenBrace,
    CloseBrace,
    OpenParen,
    Semicolon,
}

#[derive(Clone)]
struct SourceToken {
    kind: SourceTokenKind,
    line: usize,
}

pub(super) fn terminal_line(
    location: &FunctionLocation,
    pending: &PendingViolation,
) -> Option<usize> {
    location
        .terminals
        .get(pending.terminal_index)
        .filter(|terminal| terminal.terminal == pending.terminal)
        .or_else(|| {
            location
                .terminals
                .iter()
                .filter(|terminal| terminal.terminal == pending.terminal)
                .nth(pending.method_index)
        })
        .map(|terminal| terminal.line)
}

pub(super) fn function_locations(source: &str) -> Vec<FunctionLocation> {
    let tokens = source_tokens(source);
    let mut locations = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let SourceTokenKind::Ident(keyword) = &token.kind else {
            continue;
        };
        if keyword != "fn" {
            continue;
        }
        let Some(SourceToken {
            kind: SourceTokenKind::Ident(name),
            ..
        }) = tokens.get(index + 1)
        else {
            continue;
        };
        let Some(open) = tokens[index + 2..]
            .iter()
            .position(|token| {
                matches!(
                    token.kind,
                    SourceTokenKind::OpenBrace | SourceTokenKind::Semicolon
                )
            })
            .map(|offset| index + 2 + offset)
        else {
            continue;
        };
        if matches!(tokens[open].kind, SourceTokenKind::Semicolon) {
            continue;
        }
        let Some(close) = matching_close_brace(&tokens, open) else {
            continue;
        };
        let terminals = tokens[open + 1..close]
            .windows(3)
            .filter_map(
                |window| match (&window[0].kind, &window[1].kind, &window[2].kind) {
                    (
                        SourceTokenKind::Dot,
                        SourceTokenKind::Ident(method),
                        SourceTokenKind::OpenParen,
                    ) => terminal_name(method).map(|terminal| TerminalLocation {
                        terminal,
                        line: window[1].line,
                    }),
                    _ => None,
                },
            )
            .collect();
        locations.push(FunctionLocation {
            name: name.clone(),
            declaration_line: token.line,
            terminals,
        });
    }
    locations
}

fn matching_close_brace(tokens: &[SourceToken], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            SourceTokenKind::OpenBrace => depth += 1,
            SourceTokenKind::CloseBrace => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn source_tokens(source: &str) -> Vec<SourceToken> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    let mut line = 1;
    while index < bytes.len() {
        if bytes[index] == b'\n' {
            line += 1;
            index += 1;
            continue;
        }
        if bytes[index..].starts_with(b"//") {
            index = skip_line_comment(bytes, index);
            continue;
        }
        if bytes[index..].starts_with(b"/*") {
            let (next, newlines) = skip_block_comment(bytes, index);
            index = next;
            line += newlines;
            continue;
        }
        if let Some((quote, hashes)) = raw_string_start(bytes, index) {
            let (next, newlines) = skip_raw_string(bytes, quote, hashes);
            index = next;
            line += newlines;
            continue;
        }
        if let Some(quote) = normal_string_start(bytes, index) {
            let (next, newlines) = skip_quoted(bytes, quote, b'"');
            index = next;
            line += newlines;
            continue;
        }
        if bytes[index] == b'\'' {
            if let Some((next, newlines)) = skip_char_literal(bytes, index) {
                index = next;
                line += newlines;
                continue;
            }
        }
        if bytes[index].is_ascii_alphabetic() || bytes[index] == b'_' {
            let start = index;
            index += 1;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            tokens.push(SourceToken {
                kind: SourceTokenKind::Ident(source[start..index].to_string()),
                line,
            });
            continue;
        }
        let kind = match bytes[index] {
            b'.' => Some(SourceTokenKind::Dot),
            b'{' => Some(SourceTokenKind::OpenBrace),
            b'}' => Some(SourceTokenKind::CloseBrace),
            b'(' => Some(SourceTokenKind::OpenParen),
            b';' => Some(SourceTokenKind::Semicolon),
            _ => None,
        };
        if let Some(kind) = kind {
            tokens.push(SourceToken { kind, line });
        }
        index += 1;
    }
    tokens
}

fn skip_line_comment(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && bytes[index] != b'\n' {
        index += 1;
    }
    index
}

fn skip_block_comment(bytes: &[u8], mut index: usize) -> (usize, usize) {
    let mut depth = 0;
    let mut newlines = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"/*") {
            depth += 1;
            index += 2;
        } else if bytes[index..].starts_with(b"*/") {
            depth -= 1;
            index += 2;
            if depth == 0 {
                break;
            }
        } else {
            newlines += usize::from(bytes[index] == b'\n');
            index += 1;
        }
    }
    (index, newlines)
}

fn raw_string_start(bytes: &[u8], index: usize) -> Option<(usize, usize)> {
    let raw = match bytes.get(index..index + 2) {
        Some([b'b' | b'c', b'r']) => index + 1,
        _ if bytes.get(index) == Some(&b'r') => index,
        _ => return None,
    };
    let mut quote = raw + 1;
    while bytes.get(quote) == Some(&b'#') {
        quote += 1;
    }
    (bytes.get(quote) == Some(&b'"')).then_some((quote, quote - raw - 1))
}

fn skip_raw_string(bytes: &[u8], quote: usize, hashes: usize) -> (usize, usize) {
    let mut index = quote + 1;
    let mut newlines = 0;
    while index < bytes.len() {
        newlines += usize::from(bytes[index] == b'\n');
        if bytes[index] == b'"'
            && bytes
                .get(index + 1..index + 1 + hashes)
                .is_some_and(|suffix| suffix.iter().all(|byte| *byte == b'#'))
        {
            return (index + 1 + hashes, newlines);
        }
        index += 1;
    }
    (index, newlines)
}

fn normal_string_start(bytes: &[u8], index: usize) -> Option<usize> {
    if bytes.get(index) == Some(&b'"') {
        return Some(index);
    }
    matches!(bytes.get(index..index + 2), Some([b'b' | b'c', b'"'])).then_some(index + 1)
}

fn skip_quoted(bytes: &[u8], quote: usize, delimiter: u8) -> (usize, usize) {
    let mut index = quote + 1;
    let mut escaped = false;
    let mut newlines = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        newlines += usize::from(byte == b'\n');
        index += 1;
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == delimiter {
            break;
        }
    }
    (index, newlines)
}

fn skip_char_literal(bytes: &[u8], quote: usize) -> Option<(usize, usize)> {
    let limit = bytes.len().min(quote + 16);
    let mut index = quote + 1;
    let mut escaped = false;
    while index < limit && bytes[index] != b'\n' {
        let byte = bytes[index];
        index += 1;
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == b'\'' {
            return Some((index, 0));
        } else if byte.is_ascii_whitespace() {
            return None;
        }
    }
    None
}
