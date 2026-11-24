use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// Validate a decimal editing draft, including an unfinished sign or exponent.
pub fn numeric_draft(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut cursor = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let mut digits = 0;
    while bytes.get(cursor).is_some_and(u8::is_ascii_digit) {
        cursor += 1;
        digits += 1;
    }
    if bytes.get(cursor) == Some(&b'.') {
        cursor += 1;
        while bytes.get(cursor).is_some_and(u8::is_ascii_digit) {
            cursor += 1;
            digits += 1;
        }
    }
    if digits > 0 && matches!(bytes.get(cursor), Some(b'e' | b'E')) {
        cursor += 1;
        if matches!(bytes.get(cursor), Some(b'+' | b'-')) {
            cursor += 1;
        }
        while bytes.get(cursor).is_some_and(u8::is_ascii_digit) {
            cursor += 1;
        }
    }
    cursor == bytes.len() && text.parse::<f32>().map_or(true, f32::is_finite)
}

pub(super) fn accepted_input(text: &str, multiline: bool, pasted: bool) -> String {
    if !multiline {
        return if pasted {
            super::accepted_paste(text)
        } else {
            text.chars().filter(|ch| !ch.is_control()).collect()
        };
    }
    let mut accepted = String::with_capacity(text.len());
    let mut carriage_return = false;
    for ch in text.chars() {
        let previous_cr = std::mem::take(&mut carriage_return);
        match ch {
            '\n' if previous_cr => {}
            '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}' => {
                carriage_return = ch == '\r';
                accepted.push('\n');
            }
            '\t' => accepted.push('\t'),
            ch if !ch.is_control() => accepted.push(ch),
            _ => {}
        }
    }
    accepted
}

/// The start of `inserted` that fits when it replaces `replaced` of `text` in
/// a field holding at most `max_length` characters. It ends between clusters,
/// so a character drawn as one with the next is kept or cut with it.
pub(super) fn fitting<'a>(
    text: &str,
    replaced: Range<usize>,
    inserted: &'a str,
    max_length: Option<usize>,
) -> &'a str {
    let Some(max_length) = max_length else {
        return inserted;
    };
    let kept = text.chars().count() - text[replaced].chars().count();
    let mut room = max_length.saturating_sub(kept);
    let mut end = 0;
    for (at, cluster) in inserted.grapheme_indices(true) {
        let Some(left) = room.checked_sub(cluster.chars().count()) else {
            break;
        };
        room = left;
        end = at + cluster.len();
    }
    &inserted[..end]
}

/// A password's display consists of one mask per extended grapheme.
pub fn mask_text(value: &str) -> String {
    "•".repeat(value.graphemes(true).count())
}

/// Map a source byte position into the masked display.
pub fn masked_offset(value: &str, offset: usize) -> usize {
    let offset = super::clamp_grapheme_boundary(value, offset);
    value[..offset].graphemes(true).count() * "•".len()
}

/// Map a masked display position back into the stored source.
pub fn unmasked_offset(value: &str, offset: usize) -> usize {
    value
        .grapheme_indices(true)
        .nth(offset / "•".len())
        .map_or(value.len(), |(at, _)| at)
}

pub(super) fn line_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |at| at + 1)
}

pub(super) fn line_end(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |at| offset + at)
}

pub(super) fn vertical_offset(text: &str, offset: usize, down: bool) -> usize {
    let start = line_start(text, offset);
    let column = text[start..offset].graphemes(true).count();
    let target = if down {
        let end = line_end(text, offset);
        if end == text.len() {
            return offset;
        }
        end + 1
    } else {
        if start == 0 {
            return offset;
        }
        line_start(text, start - 1)
    };
    let end = line_end(text, target);
    text[target..end]
        .grapheme_indices(true)
        .nth(column)
        .map_or(end, |(at, _)| target + at)
}
