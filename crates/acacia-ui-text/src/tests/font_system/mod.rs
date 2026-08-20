use super::*;

#[cfg(feature = "embedded-font")]
#[test]
fn resolves_font_family_case_and_separator_variants() {
    let fs = FontSystem::new();

    assert_eq!(
        fs.resolve_family_name("\"jetbrains mono\", monospace")
            .as_deref(),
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
