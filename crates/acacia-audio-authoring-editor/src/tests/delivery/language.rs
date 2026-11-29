use acacia_audio::{AudioLanguageVariant, AudioLanguageVariants};

use super::{REFERENCE, VARIANTS, edited, format_variants, missing_language_lines, parse_variants};

fn variant(language: &str, reference: &str) -> AudioLanguageVariant {
    AudioLanguageVariant {
        language: language.to_owned(),
        reference: reference.to_owned(),
    }
}

fn document(languages: &[&str]) -> AudioLanguageVariants {
    AudioLanguageVariants {
        reference: "project://assets/line.wav".to_owned(),
        variants: languages
            .iter()
            .map(|language| variant(language, "project://assets/other.wav"))
            .collect(),
    }
}

#[test]
fn the_variants_field_reads_back_what_it_shows() {
    let variants = vec![
        variant("de", "project://assets/de.wav"),
        variant("fr", "project://assets/fr.wav"),
    ];
    let text = format_variants(&variants);
    assert_eq!(
        text,
        "de=project://assets/de.wav, fr=project://assets/fr.wav"
    );
    assert_eq!(parse_variants(&text).unwrap(), variants);
    assert_eq!(
        parse_variants(" de = a , ,fr=b,").unwrap(),
        vec![variant("de", "a"), variant("fr", "b")]
    );
    assert!(parse_variants("").unwrap().is_empty());
}

#[test]
fn what_could_never_import_stops_at_the_field() {
    let start = document(&["de"]);
    for (id, text, why) in [
        (VARIANTS, "de", "'de' is not language=reference"),
        (VARIANTS, "de=a, de=b", "duplicate language 'de'"),
        (VARIANTS, "=a", "language"),
        (VARIANTS, "de=", "reference"),
        (REFERENCE, "  ", "reference"),
    ] {
        let error = edited(&start, id, text).unwrap_err();
        assert!(error.contains(why), "{id} = {text}: {error}");
    }
    let changed = edited(&start, VARIANTS, "fr=b").unwrap();
    assert_eq!(changed.variants, vec![variant("fr", "b")]);
    assert_eq!(changed.reference, start.reference);
    let changed = edited(&start, REFERENCE, " other ").unwrap();
    assert_eq!(changed.reference, "other");
    assert_eq!(changed.variants, start.variants);
}

#[test]
fn the_report_names_what_each_document_lacks() {
    let documents = vec![
        ("line.acaciadata".to_owned(), document(&["de", "fr"])),
        ("other.acaciadata".to_owned(), document(&["fr"])),
        ("third.acaciadata".to_owned(), document(&[])),
    ];
    assert_eq!(
        missing_language_lines(&documents),
        [
            "Languages: de, fr",
            "other.acaciadata: missing de",
            "third.acaciadata: missing de, fr",
        ]
    );
}

#[test]
fn the_report_says_when_nothing_is_missing() {
    let documents = vec![
        ("line.acaciadata".to_owned(), document(&["de"])),
        ("other.acaciadata".to_owned(), document(&["de"])),
    ];
    assert_eq!(
        missing_language_lines(&documents),
        ["Languages: de", "Every document names them all."]
    );
    assert_eq!(
        missing_language_lines(&[("line.acaciadata".to_owned(), document(&[]))]),
        ["No document names a language yet."]
    );
    assert_eq!(
        missing_language_lines(&[]),
        ["No document names a language yet."]
    );
}

#[test]
fn a_language_document_keeps_its_source_panel() {
    crate::initialize_editor_registry();
    let titles: Vec<_> =
        acacia_audio_session_editor::document::panels_for(super::LANGUAGE_DATA_TYPE)
            .iter()
            .map(|panel| panel.title)
            .collect();
    assert!(titles.contains(&"Source"), "{titles:?}");
}
