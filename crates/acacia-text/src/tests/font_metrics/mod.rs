use super::*;
use crate::FontSystem;

/// A Noto Serif subset: 2048 units per em, an x-height of 1098 units, an
/// ascent of 2189 and a descent of 600 with no line gap, and no `0` among
/// its glyphs.
const NOTO_SERIF: &[u8] = include_bytes!("../fixtures/font-face/NotoSerif-Regular.ttf");

/// What the Noto Serif subset measures: no `0` to give `ch`, an `ex` of
/// 1098 / 2048 em, and its vertical metrics in ems.
const NOTO_SERIF_UNITS: FontUnitMetrics = FontUnitMetrics {
    zero_advance: None,
    x_height: Some(1098.0 / 2048.0),
    ascent: Some(2189.0 / 2048.0),
    descent: Some(600.0 / 2048.0),
    line_gap: Some(0.0),
};

#[cfg(feature = "embedded-font")]
#[test]
fn ch_and_ex_are_the_first_available_fonts_zero_advance_and_x_height() {
    let fonts = FontSystem::new().metrics_source();
    // JetBrains Mono: 1000 units per em, a `0` 600 units wide, an x-height
    // of 550 units, an ascent of 1020 and a descent of 300 with no line gap.
    let jetbrains_mono = FontUnitMetrics {
        zero_advance: Some(0.6),
        x_height: Some(0.55),
        ascent: Some(1.02),
        descent: Some(0.3),
        line_gap: Some(0.0),
    };

    assert_eq!(
        fonts.unit_metrics("\"JetBrains Mono\"", 400, FontStyle::Normal),
        jetbrains_mono
    );
    assert_eq!(
        fonts.unit_metrics("Missing, monospace", 400, FontStyle::Normal),
        jetbrains_mono,
        "the first family a face answers is the one measured"
    );
    assert_eq!(
        fonts.unit_metrics("Missing", 700, FontStyle::Italic),
        jetbrains_mono,
        "a list nothing answers is measured in the sans-serif text falls back to"
    );
}

#[test]
fn a_font_that_has_no_zero_leaves_ch_unmeasured() {
    let mut system = FontSystem::new();
    assert!(system.register_font_data(NOTO_SERIF.to_vec()));

    assert_eq!(
        system
            .metrics_source()
            .unit_metrics("Missing, \"Noto Serif\", monospace", 400, FontStyle::Normal),
        NOTO_SERIF_UNITS
    );
}

#[test]
fn a_family_registered_under_an_alias_is_measured_by_that_alias() {
    let mut system = FontSystem::new();
    assert!(system.register_font_face("Display", 400, FontStyle::Normal, NOTO_SERIF.to_vec()));

    assert_eq!(
        system.metrics_source().unit_metrics("Display", 400, FontStyle::Normal),
        NOTO_SERIF_UNITS
    );
}

#[test]
fn a_source_with_no_font_measures_nothing() {
    let nothing = FontMetricsSource::default();

    assert_eq!(
        nothing.unit_metrics("serif", 400, FontStyle::Normal),
        FontUnitMetrics::default()
    );
}

#[test]
fn a_snapshot_is_the_same_until_a_face_is_added_and_keeps_its_fonts() {
    let mut system = FontSystem::new();
    let before = system.metrics_source();
    assert!(before.same_fonts(&system.metrics_source()));
    assert!(before.same_fonts(&before.clone()));

    assert!(system.register_font_data(NOTO_SERIF.to_vec()));
    let after = system.metrics_source();

    assert!(!before.same_fonts(&after), "a face was added");
    assert!(after.same_fonts(&system.metrics_source()));
    assert_eq!(
        after.unit_metrics("Noto Serif", 400, FontStyle::Normal),
        NOTO_SERIF_UNITS
    );
    assert_ne!(
        before.unit_metrics("Noto Serif", 400, FontStyle::Normal),
        NOTO_SERIF_UNITS,
        "a snapshot holds the fonts it was taken with"
    );
    assert_eq!(
        after.unit_metrics("Noto Serif", 400, FontStyle::Normal),
        NOTO_SERIF_UNITS,
        "a measurement asked for again answers the same"
    );
}

/// A copy of `NOTO_SERIF` whose `hhea` `lineGap` field is set to `line_gap`
/// font units (`NOTO_SERIF` has `USE_TYPO_METRICS` clear, so `hhea` governs).
fn noto_serif_with_line_gap(line_gap: i16) -> Vec<u8> {
    const LINE_GAP_OFFSET: usize = 8;

    let mut data = NOTO_SERIF.to_vec();
    let tables = u16::from_be_bytes([data[4], data[5]]) as usize;
    let table = (0..tables)
        .map(|index| 12 + index * 16)
        .find(|record| &data[*record..*record + 4] == b"hhea")
        .map(|record| {
            let offset: [u8; 4] = data[record + 8..record + 12]
                .try_into()
                .expect("a table record states a four-byte offset");
            u32::from_be_bytes(offset) as usize
        })
        .expect("Noto Serif has an hhea table");
    data[table + LINE_GAP_OFFSET..table + LINE_GAP_OFFSET + 2].copy_from_slice(&line_gap.to_be_bytes());
    data
}

#[test]
fn line_gap_is_measured_in_ems() {
    let mut system = FontSystem::new();
    let data = noto_serif_with_line_gap(512);
    assert!(system.register_font_face("GappedSerif", 400, FontStyle::Normal, data));

    let metrics = system
        .metrics_source()
        .unit_metrics("GappedSerif", 400, FontStyle::Normal);
    assert_eq!(metrics.line_gap, Some(512.0 / 2048.0));
}
