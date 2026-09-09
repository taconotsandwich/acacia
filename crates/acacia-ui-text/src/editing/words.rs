use unicode_segmentation::UnicodeSegmentation;

/// The start of the word before `byte`, or `0` when there is none.
///
/// Words are UAX #29 words, so the runs of spaces, punctuation and symbols
/// between them are stepped over rather than stopped in: a caret after
/// `"one,  two"` moves to the start of `two`, then to the start of `one`, and
/// then to the start of the text.
pub(super) fn previous_word_start(text: &str, byte: usize) -> usize {
    text.unicode_word_indices()
        .map(|(start, _)| start)
        .take_while(|&start| start < byte)
        .last()
        .unwrap_or(0)
}

/// The end of the word after `byte`, or the end of the text when there is none.
pub(super) fn next_word_end(text: &str, byte: usize) -> usize {
    text.unicode_word_indices()
        .map(|(start, word)| start + word.len())
        .find(|&end| end > byte)
        .unwrap_or(text.len())
}
