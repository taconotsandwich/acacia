use acacia_ui_style::TextTransform;
use unicode_segmentation::UnicodeSegmentation;

/// Greek capital sigma, whose lower case form depends on where in a word it
/// stands.
const CAPITAL_SIGMA: char = '\u{03a3}';
/// The form a capital sigma takes at the end of a word.
const FINAL_SIGMA: char = '\u{03c2}';

/// The case mapping one fragment's `text-transform` applies, resolved against
/// that fragment's own text.
///
/// Two of the transforms read more than the character in front of them:
/// `capitalize` needs to know which letter opens a word, and `lowercase` needs
/// to know whether a sigma ends one. Both answers come from the same word
/// segmentation, so they are worked out once for the whole fragment and looked
/// up by source offset while preparation walks it.
pub(crate) struct TextCase {
    transform: TextTransform,
    /// The source offsets this transform treats specially, ascending: the
    /// word-opening letters under `capitalize`, and the word-ending capital
    /// sigmas under `lowercase`. Empty for the transforms that read only the
    /// character in front of them.
    marked: Vec<usize>,
}

impl TextCase {
    pub(crate) fn resolve(text: &str, transform: TextTransform) -> Self {
        let marked = match transform {
            TextTransform::Capitalize => word_opening_letters(text),
            TextTransform::Lowercase => word_ending_sigmas(text),
            TextTransform::None | TextTransform::Uppercase => Vec::new(),
        };
        Self { transform, marked }
    }

    /// The transformed form of the source `character` at `offset`, or `None`
    /// when the transform leaves it exactly as authored.
    ///
    /// Returning `None` for an unchanged character is what keeps ordinary text
    /// mapping byte for byte: preparation then pushes the source bytes and the
    /// piece merges into the surrounding verbatim run. Only the characters the
    /// transform actually rewrites cost a run of their own, and each of those
    /// maps to the source bytes it came from however many bytes it grew to.
    pub(crate) fn character(&self, offset: usize, character: char) -> Option<String> {
        match self.transform {
            TextTransform::None => None,
            TextTransform::Uppercase => changed(character, character.to_uppercase().collect()),
            TextTransform::Lowercase => {
                if character == CAPITAL_SIGMA && self.is_marked(offset) {
                    return Some(String::from(FINAL_SIGMA));
                }
                changed(character, character.to_lowercase().collect())
            }
            TextTransform::Capitalize => self
                .is_marked(offset)
                .then(|| changed(character, character.to_uppercase().collect()))
                .flatten(),
        }
    }

    fn is_marked(&self, offset: usize) -> bool {
        self.marked.binary_search(&offset).is_ok()
    }
}

/// `mapped` when it differs from the single character it was mapped from.
fn changed(character: char, mapped: String) -> Option<String> {
    let mut characters = mapped.chars();
    match (characters.next(), characters.next()) {
        (Some(only), None) if only == character => None,
        _ => Some(mapped),
    }
}

/// Whether a character carries case, which is what the sigma rule counts.
fn is_cased(character: char) -> bool {
    character.is_lowercase() || character.is_uppercase()
}

/// The offset of the first letter of every word in `text`, ascending.
///
/// A word here is a Unicode word segment, so an apostrophe inside a word does
/// not open a new one while a hyphen between two words does, and the letter is
/// the segment's first letter or digit rather than its first character, so a
/// quoted word capitalises the word rather than the quote.
fn word_opening_letters(text: &str) -> Vec<usize> {
    text.split_word_bound_indices()
        .filter_map(|(offset, word)| {
            word.char_indices()
                .find(|(_, character)| character.is_alphanumeric())
                .map(|(inside, _)| offset + inside)
        })
        .collect()
}

/// The offset of every capital sigma in `text` that stands at the end of a
/// word, ascending.
///
/// Greek writes a different sigma there, and it is the only case mapping in
/// Unicode that depends on where in a word the character stands. The word
/// segments bound the search, so the cased letter that decides the form is one
/// in the same word rather than the next word along.
fn word_ending_sigmas(text: &str) -> Vec<usize> {
    let mut sigmas = Vec::new();
    for (offset, word) in text.split_word_bound_indices() {
        let mut after_cased = false;
        for (inside, character) in word.char_indices() {
            let ends_word = || !word[inside + character.len_utf8()..].chars().any(is_cased);
            if character == CAPITAL_SIGMA && after_cased && ends_word() {
                sigmas.push(offset + inside);
            }
            after_cased |= is_cased(character);
        }
    }
    sigmas
}

#[cfg(test)]
#[path = "tests/transform/mod.rs"]
mod tests;
