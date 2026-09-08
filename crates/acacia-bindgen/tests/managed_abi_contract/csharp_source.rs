pub(super) struct SourceViews {
    pub(super) code: String,
    pub(super) without_comments: String,
}

impl SourceViews {
    pub(super) fn new(source: &str) -> Result<Self, &'static str> {
        let bytes = source.as_bytes();
        let mut code = bytes.to_vec();
        let mut without_comments = bytes.to_vec();
        let mut cursor = 0;
        while cursor < bytes.len() {
            let mut expressions = Vec::new();
            if let Some(end) = comment_end(bytes, cursor)? {
                mask(&mut code[cursor..end]);
                mask(&mut without_comments[cursor..end]);
                cursor = end;
            } else if let Some(end) = literal_end(bytes, cursor, &mut expressions)? {
                mask(&mut code[cursor..end]);
                for expression in expressions {
                    let views = Self::new(&source[expression.clone()])?;
                    code[expression.clone()].copy_from_slice(views.code.as_bytes());
                    without_comments[expression].copy_from_slice(views.without_comments.as_bytes());
                }
                cursor = end;
            } else {
                cursor += 1;
            }
        }
        Ok(Self {
            code: String::from_utf8(code).expect("masking preserves UTF-8 boundaries"),
            without_comments: String::from_utf8(without_comments)
                .expect("masking preserves UTF-8 boundaries"),
        })
    }
}

fn mask(bytes: &mut [u8]) {
    // Keep line numbers and token boundaries in both views. Import arguments
    // retain their literal values only in the declaration-parsing view.
    for byte in bytes {
        if !matches!(*byte, b'\n' | b'\r') {
            *byte = b' ';
        }
    }
}

fn comment_end(bytes: &[u8], start: usize) -> Result<Option<usize>, &'static str> {
    if bytes[start..].starts_with(b"//") {
        return Ok(Some(
            bytes[start..]
                .iter()
                .position(|byte| matches!(*byte, b'\n' | b'\r'))
                .map_or(bytes.len(), |offset| start + offset),
        ));
    }
    if bytes[start..].starts_with(b"/*") {
        return bytes[start + 2..]
            .windows(2)
            .position(|pair| pair == b"*/")
            .map(|offset| Some(start + 2 + offset + 2))
            .ok_or("unterminated C# block comment");
    }
    Ok(None)
}

fn run_length(bytes: &[u8], start: usize, value: u8) -> usize {
    bytes[start..]
        .iter()
        .take_while(|byte| **byte == value)
        .count()
}

fn literal_end(
    bytes: &[u8],
    start: usize,
    expressions: &mut Vec<Range<usize>>,
) -> Result<Option<usize>, &'static str> {
    let mut quote = start;
    let mut dollars = run_length(bytes, quote, b'$');
    quote += dollars;
    let verbatim = bytes.get(quote) == Some(&b'@');
    if verbatim {
        quote += 1;
        if dollars == 0 && bytes.get(quote) == Some(&b'$') {
            dollars = 1;
            quote += 1;
        }
    }
    let Some(&delimiter) = bytes.get(quote) else {
        return Ok(None);
    };
    if delimiter != b'"' && !(delimiter == b'\'' && quote == start) {
        return Ok(None);
    }
    let quotes = run_length(bytes, quote, b'"');
    if !verbatim && quotes >= 3 {
        return raw_string_end(bytes, quote + quotes, quotes, dollars, expressions).map(Some);
    }
    let mut cursor = quote + 1;
    while cursor < bytes.len() {
        if bytes[cursor] == delimiter {
            if verbatim && bytes.get(cursor + 1) == Some(&delimiter) {
                cursor += 2;
                continue;
            }
            return Ok(Some(cursor + 1));
        }
        if !verbatim && bytes[cursor] == b'\\' {
            cursor += 2;
        } else if dollars > 0 && bytes[cursor] == b'{' {
            cursor = if bytes.get(cursor + 1) == Some(&b'{') {
                cursor + 2
            } else {
                let (end, expression_end) = interpolation_end(bytes, cursor + 1, 1)?;
                expressions.push(cursor + 1..expression_end);
                end
            };
        } else {
            cursor += 1;
        }
    }
    Err("unterminated C# quoted literal")
}

fn raw_string_end(
    bytes: &[u8],
    mut cursor: usize,
    quotes: usize,
    dollars: usize,
    expressions: &mut Vec<Range<usize>>,
) -> Result<usize, &'static str> {
    while cursor < bytes.len() {
        if bytes[cursor] == b'"' && run_length(bytes, cursor, b'"') >= quotes {
            return Ok(cursor + quotes);
        }
        if dollars > 0 && bytes[cursor] == b'{' {
            let braces = run_length(bytes, cursor, b'{');
            cursor += braces;
            if braces >= dollars {
                let (end, expression_end) = interpolation_end(bytes, cursor, dollars)?;
                expressions.push(cursor..expression_end);
                cursor = end;
            }
        } else {
            cursor += 1;
        }
    }
    Err("unterminated C# raw string literal")
}

fn interpolation_end(
    bytes: &[u8],
    mut cursor: usize,
    closing_braces: usize,
) -> Result<(usize, usize), &'static str> {
    let mut depth = 0;
    let mut groups = 0;
    let mut format_start = None;
    while cursor < bytes.len() {
        if bytes[cursor] == b'}' && depth == 0 && run_length(bytes, cursor, b'}') >= closing_braces
        {
            return Ok((cursor + closing_braces, format_start.unwrap_or(cursor)));
        }
        if format_start.is_some() {
            cursor += 1;
            continue;
        }
        if let Some(end) = comment_end(bytes, cursor)? {
            cursor = end;
            continue;
        }
        if let Some(end) = literal_end(bytes, cursor, &mut Vec::new())? {
            cursor = end;
            continue;
        }
        match bytes[cursor] {
            b'{' => depth += 1,
            b'}' if depth > 0 => depth -= 1,
            b'(' | b'[' => groups += 1,
            b')' | b']' if groups > 0 => groups -= 1,
            b':' if depth == 0
                && groups == 0
                && !bytes[..cursor].ends_with(b":")
                && bytes.get(cursor + 1) != Some(&b':') =>
            {
                format_start = Some(cursor);
            }
            _ => {}
        }
        cursor += 1;
    }
    Err("unterminated C# string interpolation")
}
use std::ops::Range;
