use super::*;

fn id(window: u64, slot: u64, generation: u32) -> UiDynamicSourceId {
    UiDynamicSourceId::new(WindowId(window), UiElementId::new(slot, generation))
}

#[test]
fn rgba8_frame_bytes_are_four_per_pixel() {
    assert_eq!(UiDynamicSourceFormat::Rgba8.frame_bytes(4, 3), 48);
    assert_eq!(UiDynamicSourceFormat::Rgba8.frame_bytes(0, 3), 0);
}

#[test]
fn an_id_is_the_window_and_the_element_occupant() {
    assert_eq!(id(1, 7, 2), id(1, 7, 2));
    assert_ne!(id(1, 7, 2), id(2, 7, 2));
    assert_ne!(id(1, 7, 2), id(1, 8, 2));
    assert_ne!(id(1, 7, 2), id(1, 7, 3));
}

#[test]
fn ids_that_compare_equal_hash_equal() {
    let mut sources = UiDynamicImageSources::new();
    sources.register(id(1, 7, 2), UiDynamicSourceFormat::Rgba8);
    assert_eq!(
        sources.format(id(1, 7, 2)),
        Some(UiDynamicSourceFormat::Rgba8)
    );
}

#[test]
fn registering_reports_whether_the_source_is_new() {
    let mut sources = UiDynamicImageSources::new();
    assert!(sources.register(id(1, 0, 1), UiDynamicSourceFormat::Rgba8));
    assert!(!sources.register(id(1, 0, 1), UiDynamicSourceFormat::Rgba8));
    assert_eq!(sources.len(), 1);
}

#[test]
fn unregistering_reports_whether_the_source_was_there() {
    let mut sources = UiDynamicImageSources::new();
    sources.register(id(1, 0, 1), UiDynamicSourceFormat::Rgba8);
    assert!(sources.unregister(id(1, 0, 1)));
    assert!(!sources.unregister(id(1, 0, 1)));
    assert!(sources.is_empty());
}

#[test]
fn a_remounted_element_is_a_different_source() {
    let mut sources = UiDynamicImageSources::new();
    sources.register(id(1, 4, 1), UiDynamicSourceFormat::Rgba8);
    assert!(sources.contains(id(1, 4, 1)));
    assert!(!sources.contains(id(1, 4, 2)));
    assert_eq!(sources.format(id(1, 4, 2)), None);
}

#[test]
fn the_same_element_on_two_windows_is_two_sources() {
    let mut sources = UiDynamicImageSources::new();
    sources.register(id(1, 4, 1), UiDynamicSourceFormat::Rgba8);
    sources.register(id(2, 4, 1), UiDynamicSourceFormat::Rgba8);
    assert_eq!(sources.len(), 2);
}

#[test]
fn iter_reports_every_registered_source() {
    let mut sources = UiDynamicImageSources::new();
    sources.register(id(1, 4, 1), UiDynamicSourceFormat::Rgba8);
    sources.register(id(1, 5, 1), UiDynamicSourceFormat::Rgba8);
    let mut seen: Vec<u64> = sources.iter().map(|(id, _)| id.element.slot).collect();
    seen.sort_unstable();
    assert_eq!(seen, vec![4, 5]);
}

#[test]
fn a_refusal_says_which_counts_disagreed() {
    let refusal = UiDynamicSourceRefusal::PixelCountMismatch {
        expected: 48,
        found: 12,
    };
    let text = refusal.to_string();
    assert!(text.contains("48"), "{text}");
    assert!(text.contains("12"), "{text}");
}
