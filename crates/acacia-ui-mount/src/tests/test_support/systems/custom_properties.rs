// -----------------------------------------------------------------------
// Custom property invalidation: a changed value restyles its readers
// -----------------------------------------------------------------------

/// The stylesheet both passes of the test below use, with `--gap` set to
/// `gap`.
pub fn custom_property_css(gap: &str) -> String {
    format!(
        "#root {{ --gap: {gap}; }} #reader {{ width: var(--gap); }} #bystander {{ width: 1px; }}"
    )
}
