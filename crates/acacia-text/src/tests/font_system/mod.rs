use super::*;
#[cfg(feature = "embedded-font")]
#[test]
fn resolves_font_family_case_and_separator_variants() {
    let fs = FontSystem::new();

    assert_eq!(
        fs.resolve_family_name("\"jetbrains mono\", monospace").as_deref(),
        Some("JetBrains Mono")
    );
    assert_eq!(
        fs.resolve_family_name("jetbrains_mono").as_deref(),
        Some("JetBrains Mono")
    );
}

#[cfg(feature = "embedded-font")]
#[test]
fn register_font_data_reports_new_faces() {
    let mut fs = FontSystem::new();

    assert!(!fs.register_font_data(Vec::new()));
    assert!(fs.register_font_data(JETBRAINS_MONO.to_vec()));
}

#[cfg(feature = "embedded-font")]
#[test]
fn embedded_font_populates_database() {
    assert!(FontSystem::new().face_count() > 0);
}

#[cfg(not(feature = "embedded-font"))]
#[test]
fn database_starts_empty_without_embedded_font() {
    let fs = FontSystem::new();

    assert_eq!(fs.face_count(), 0);
    assert_eq!(fs.resolve_family_name("jetbrains mono"), None);
    // The registration API is unchanged; empty data still registers nothing.
    assert!(!FontSystem::new().register_font_data(Vec::new()));
}

/// A copy of the embedded face that the database reads as being drawn in
/// `style`.
///
/// A face states its slant in the `fsSelection` field of its `OS/2` table, so
/// setting the two bits read there is enough to register a second face of the
/// same family standing in for an italic or an oblique one. Nothing rasterizes
/// these copies: the tests that use them ask which slants a family offers, not
/// what its glyphs look like.
#[cfg(feature = "embedded-font")]
fn face_marked_as(style: FontStyle) -> Vec<u8> {
    /// Offset of `fsSelection` inside the `OS/2` table.
    const SELECTION: usize = 62;
    const REGULAR: u16 = 1 << 6;
    const ITALIC: u16 = 1 << 0;
    const OBLIQUE: u16 = 1 << 9;

    let mut data = JETBRAINS_MONO.to_vec();
    let tables = u16::from_be_bytes([data[4], data[5]]) as usize;
    let table = (0..tables)
        .map(|index| 12 + index * 16)
        .find(|record| &data[*record..*record + 4] == b"OS/2")
        .map(|record| {
            let offset: [u8; 4] = data[record + 8..record + 12]
                .try_into()
                .expect("a table record states a four-byte offset");
            u32::from_be_bytes(offset) as usize
        })
        .expect("the embedded face has an OS/2 table");

    let field = table + SELECTION;
    let mut selection = u16::from_be_bytes([data[field], data[field + 1]]);
    selection &= !(REGULAR | ITALIC | OBLIQUE);
    selection |= match style {
        FontStyle::Normal => REGULAR,
        FontStyle::Italic => ITALIC,
        FontStyle::Oblique => OBLIQUE,
    };
    data[field..field + 2].copy_from_slice(&selection.to_be_bytes());
    data
}

#[cfg(feature = "embedded-font")]
#[test]
fn a_family_drawn_in_the_requested_slant_is_set_in_it_and_reported_nowhere() {
    let mut fs = FontSystem::new();
    assert!(fs.register_font_data(face_marked_as(FontStyle::Italic)));

    for requested in [FontStyle::Normal, FontStyle::Italic] {
        assert_eq!(fs.select_style(Some("JetBrains Mono"), requested), requested);
    }
    assert_eq!(fs.reported_missing_style_count(), 0);
}

#[cfg(feature = "embedded-font")]
#[test]
fn a_slant_no_face_is_drawn_in_is_synthesized_and_reported_once() {
    let mut fs = FontSystem::new();
    fs.set_pending_fonts(true);
    assert_eq!(
        fs.select_style(Some("JetBrains Mono"), FontStyle::Italic),
        FontStyle::Italic
    );
    assert_eq!(fs.reported_missing_style_count(), 0);
    assert!(fs.set_pending_fonts(false));

    // The embedded family ships one upright face, so nothing in it answers a
    // slanted request and the request stands: the shaper skews the upright
    // design rather than setting the text upright.
    assert_eq!(
        fs.select_style(Some("JetBrains Mono"), FontStyle::Italic),
        FontStyle::Italic
    );
    assert_eq!(
        fs.select_style(Some("JetBrains Mono"), FontStyle::Oblique),
        FontStyle::Oblique
    );
    assert_eq!(fs.reported_missing_style_count(), 2);

    fs.select_style(Some("JetBrains Mono"), FontStyle::Italic);
    assert_eq!(fs.reported_missing_style_count(), 2);
}

#[cfg(feature = "embedded-font")]
#[test]
fn a_real_slanted_face_answers_before_the_slant_is_synthesized() {
    let mut fs = FontSystem::new();
    assert!(fs.register_font_data(face_marked_as(FontStyle::Oblique)));

    assert_eq!(
        fs.select_style(Some("JetBrains Mono"), FontStyle::Italic),
        FontStyle::Oblique
    );
    assert_eq!(fs.reported_missing_style_count(), 1);
}

/// An upright request has no near neighbour to fall back to, so the order it
/// takes a family's slanted faces in is stated rather than left to whichever
/// face the database enumerates first.
#[cfg(feature = "embedded-font")]
#[test]
fn an_upright_request_takes_an_oblique_face_before_an_italic_one() {
    let mut db = cosmic_text::fontdb::Database::new();
    db.load_font_data(face_marked_as(FontStyle::Italic));
    db.load_font_data(face_marked_as(FontStyle::Oblique));
    let mut fs = FontSystem {
        inner: cosmic_text::FontSystem::new_with_locale_and_db(String::from("en-US"), db),
        pending_fonts: false,
        custom_db: cosmic_text::fontdb::Database::new(),
        custom_faces: HashMap::new(),
        reported_missing_glyphs: HashSet::new(),
        reported_missing_styles: HashSet::new(),
        metrics_source: std::sync::Mutex::new(None),
        revision: 0,
    };
    assert_eq!(
        fs.select_style(Some("JetBrains Mono"), FontStyle::Normal),
        FontStyle::Oblique
    );
    assert_eq!(fs.reported_missing_style_count(), 1);
}

#[cfg(feature = "embedded-font")]
#[test]
fn a_text_that_names_no_family_is_answered_by_the_fallback_family() {
    let mut fs = FontSystem::new();

    // The embedded database answers every generic with the one family it has,
    // so a text with no family of its own reads the same faces a text naming
    // that family does.
    assert_eq!(fs.select_style(None, FontStyle::Italic), FontStyle::Italic);
    assert_eq!(fs.reported_missing_style_count(), 1);

    assert!(fs.register_font_data(face_marked_as(FontStyle::Italic)));
    assert_eq!(fs.select_style(None, FontStyle::Italic), FontStyle::Italic);
    assert_eq!(fs.reported_missing_style_count(), 0);
}

#[cfg(feature = "embedded-font")]
#[test]
fn a_family_with_no_faces_at_all_leaves_the_request_alone() {
    let mut fs = FontSystem::new();

    assert_eq!(
        fs.select_style(Some("Nothing Registered"), FontStyle::Italic),
        FontStyle::Italic
    );
    assert_eq!(fs.reported_missing_style_count(), 0);
}

#[cfg(feature = "embedded-font")]
#[test]
fn resolves_generic_families_font_face_aliases_and_fallback_chains() {
    let mut fs = FontSystem::new();

    for generic in ["serif", "sans-serif", "monospace", "cursive", "fantasy", "system-ui"] {
        assert!(
            fs.resolve_family_name(generic).is_some(),
            "generic family `{generic}` should resolve"
        );
    }

    assert!(fs.register_font_face(
        "CustomDisplay",
        700,
        FontStyle::Italic,
        face_marked_as(FontStyle::Italic)
    ));
    assert_eq!(
        fs.resolve_family_name("\"CustomDisplay\", sans-serif").as_deref(),
        Some("JetBrains Mono")
    );
    let chain = fs.resolve_family_chain("MissingFont, CustomDisplay, monospace", 700, FontStyle::Italic);
    assert_eq!(chain.len(), 2);
    assert!(chain[0].face_ids.is_some());
    assert!(fs.candidate_covers_char(&chain[0], 'A', 700));
    assert!(!fs.candidate_covers_char(&chain[0], '\u{4e16}', 700));
}
