use super::*;
fn cased(text: &str, transform: TextTransform) -> String {
    let case = TextCase::resolve(text, transform, None);
    let mut out = String::new();
    for (offset, character) in text.char_indices() {
        match case.character(offset, character) {
            Some(mapped) => out.push_str(&mapped),
            None => out.push(character),
        }
    }
    out
}

#[test]
fn none_renders_every_character_as_authored() {
    let case = TextCase::resolve("Handgloves", TextTransform::None, None);
    for (offset, character) in "Handgloves".char_indices() {
        assert_eq!(case.character(offset, character), None);
    }
}

#[test]
fn upper_and_lower_case_map_every_letter() {
    assert_eq!(cased("Handgloves 42", TextTransform::Uppercase), "HANDGLOVES 42");
    assert_eq!(cased("Handgloves 42", TextTransform::Lowercase), "handgloves 42");
}

#[test]
fn a_letter_already_in_the_case_asked_for_is_left_alone() {
    // The unchanged answer is what lets preparation keep the source bytes and
    // the byte-for-byte mapping that comes with them.
    let case = TextCase::resolve("AB", TextTransform::Uppercase, None);
    assert_eq!(case.character(0, 'A'), None);
    assert_eq!(case.character(1, 'B'), None);
}

#[test]
fn a_case_mapping_that_grows_is_reported_whole() {
    // Sharp s upper cases to two letters, and the dotted capital I lower cases
    // to a letter plus a combining dot.
    let case = TextCase::resolve("\u{00df}", TextTransform::Uppercase, None);
    assert_eq!(case.character(0, '\u{00df}').as_deref(), Some("SS"));
    let case = TextCase::resolve("\u{0130}", TextTransform::Lowercase, None);
    assert_eq!(case.character(0, '\u{0130}').as_deref(), Some("i\u{0307}"));
}

#[test]
fn capitalize_opens_every_word_and_leaves_the_rest_authored() {
    assert_eq!(cased("hello wORLD", TextTransform::Capitalize), "Hello WORLD");
    // A word segment is not broken by an apostrophe but is by a hyphen, so one
    // of these is one word and the other is two.
    assert_eq!(cased("don't", TextTransform::Capitalize), "Don't");
    assert_eq!(cased("up-to-date", TextTransform::Capitalize), "Up-To-Date");
}

#[test]
fn capitalize_opens_a_word_at_its_first_letter_not_its_first_character() {
    // The quote is not a letter, so the word it wraps is the thing capitalised.
    assert_eq!(
        cased("\u{2018}quoted\u{2019}", TextTransform::Capitalize),
        "\u{2018}Quoted\u{2019}"
    );
    // A digit is a letter unit of its own, and upper casing one changes
    // nothing, so an ordinal is left as authored.
    assert_eq!(cased("1st place", TextTransform::Capitalize), "1st Place");
}

#[test]
fn lowercase_writes_the_final_form_of_a_sigma_that_ends_a_word() {
    // The only case mapping in Unicode that reads where in a word its
    // character stands.
    assert_eq!(
        cased("\u{039f}\u{0394}\u{039f}\u{03a3}", TextTransform::Lowercase),
        "\u{03bf}\u{03b4}\u{03bf}\u{03c2}"
    );
    // Inside a word it is the ordinary lower case sigma, and a sigma that
    // opens a word has no preceding letter to end.
    assert_eq!(cased("\u{03a3}\u{03a3}", TextTransform::Lowercase), "\u{03c3}\u{03c2}");
    assert_eq!(
        cased("\u{039f}\u{03a3}\u{039f}", TextTransform::Lowercase),
        "\u{03bf}\u{03c3}\u{03bf}"
    );
}

#[test]
fn a_sigma_reads_only_the_word_it_stands_in() {
    // Without the word bounds the letter opening the next word would look like
    // one that continues this one, and the sigma would take the wrong form.
    assert_eq!(
        cased("\u{039f}\u{03a3} \u{039f}\u{03a3}", TextTransform::Lowercase),
        "\u{03bf}\u{03c2} \u{03bf}\u{03c2}"
    );
}

#[test]
fn only_a_cased_letter_decides_the_form_of_a_sigma() {
    // A digit joins a word without carrying case: it gives a sigma no letter
    // to end, and the word running on past the sigma in digits alone still
    // leaves the sigma ending its letters.
    assert_eq!(cased("1\u{03a3}", TextTransform::Lowercase), "1\u{03c3}");
    assert_eq!(
        cased("\u{039f}\u{03a3}1", TextTransform::Lowercase),
        "\u{03bf}\u{03c2}1"
    );
}

/// Case `text` under `transform` as content written in `language`.
fn cased_in(language: &str, text: &str, transform: TextTransform) -> String {
    let case = TextCase::resolve(text, transform, Some(language));
    let mut out = String::new();
    for (offset, character) in text.char_indices() {
        match case.character(offset, character) {
            Some(mapped) => out.push_str(&mapped),
            None => out.push(character),
        }
    }
    out
}

#[test]
fn turkic_content_keeps_the_dot_on_i_in_both_cases() {
    for language in ["tr", "TR", "az-Latn", "tr_TR"] {
        assert_eq!(
            cased_in(language, "istanbul", TextTransform::Uppercase),
            "\u{0130}STANBUL"
        );
        assert_eq!(
            cased_in(language, "ISPARTA", TextTransform::Lowercase),
            "\u{0131}sparta"
        );
        assert_eq!(cased_in(language, "\u{0130}zmir", TextTransform::Lowercase), "izmir");
        assert_eq!(cased_in(language, "izmir", TextTransform::Capitalize), "\u{0130}zmir");
    }
}

#[test]
fn other_languages_case_i_by_the_default_mapping() {
    for language in ["en", "trk", "", "de-AT"] {
        assert_eq!(cased_in(language, "istanbul", TextTransform::Uppercase), "ISTANBUL");
        assert_eq!(cased_in(language, "ISPARTA", TextTransform::Lowercase), "isparta");
    }
}
