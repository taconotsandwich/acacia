use super::id_tests::PINNED;
use super::*;
use crate::computed::ComputedStyle;

#[test]
fn formatted_computed_declarations_round_trip_every_longhand() {
    let initial = ComputedStyle::default();
    for row in longhands() {
        let name = row.name();
        let initial_decl = row
            .computed_declaration(&initial)
            .unwrap_or_else(|| panic!("{name} cannot be read from initial"));
        let initial_css = initial_decl.format_css();
        let reparsed_initial = row
            .parse_value(&initial_css)
            .unwrap_or_else(|error| panic!("`{name}: {initial_css}` failed to reparse: {error}"));
        let mut restored_initial = ComputedStyle::default();
        row.apply(&mut restored_initial, &reparsed_initial);
        assert!(
            !row.changed(&initial, &restored_initial),
            "{name} initial formatted `{initial_css}` drifted"
        );

        let sample = PINNED
            .iter()
            .find(|(_, pinned, _)| *pinned == name)
            .map(|(_, _, value)| *value)
            .expect("pinned sample");
        let parsed_sample = row
            .parse_value(sample)
            .unwrap_or_else(|error| panic!("`{name}: {sample}` must parse: {error}"));
        let mut styled = ComputedStyle::default();
        row.apply(&mut styled, &parsed_sample);
        let styled_decl = row.computed_declaration(&styled).unwrap();
        let styled_css = styled_decl.format_css();
        let reparsed_styled = row
            .parse_value(&styled_css)
            .unwrap_or_else(|error| panic!("`{name}: {styled_css}` failed to reparse: {error}"));
        let mut restored_styled = ComputedStyle::default();
        row.apply(&mut restored_styled, &reparsed_styled);
        assert!(
            !row.changed(&styled, &restored_styled),
            "{name} sample `{sample}` formatted `{styled_css}` drifted"
        );
    }
}
