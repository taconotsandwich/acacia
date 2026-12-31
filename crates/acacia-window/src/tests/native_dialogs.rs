use super::*;

const PLATFORMS: [FilterPlatform; 3] = [FilterPlatform::MacOs, FilterPlatform::Windows, FilterPlatform::Other];

fn filter(name: &str, extensions: &[&str]) -> FileDialogFilter {
    FileDialogFilter {
        name: name.to_owned(),
        extensions: extensions.iter().map(|&extension| extension.to_owned()).collect(),
    }
}

/// The names of the filters a platform's dialog gets, in order.
fn forwarded(filters: &[FileDialogFilter], platform: FilterPlatform) -> Vec<&str> {
    rfd_filters(filters, platform)
        .into_iter()
        .map(|filter| filter.name.as_str())
        .collect()
}

/// The extension `rfd` hands to `SetDefaultExtension` on Windows: the first
/// one of the first filter it is given.
fn windows_default_extension(filters: &[FileDialogFilter]) -> Option<&str> {
    rfd_filters(filters, FilterPlatform::Windows)
        .first()
        .and_then(|filter| filter.extensions.first())
        .map(String::as_str)
}

#[test]
fn filters_without_a_wildcard_reach_every_platform_unchanged() {
    let filters = [filter("Images", &["png", "jpg"]), filter("Text", &["txt"])];
    for platform in PLATFORMS {
        assert_eq!(rfd_filters(&filters, platform), filters.iter().collect::<Vec<_>>());
    }
    assert!(PLATFORMS.iter().all(|&platform| rfd_filters(&[], platform).is_empty()));
}

#[test]
fn a_wildcard_filter_after_a_named_one_is_kept_on_windows_and_dropped_on_macos() {
    let filters = [filter("Images", &["png"]), filter("All files", &["*"])];
    assert_eq!(forwarded(&filters, FilterPlatform::Windows), ["Images", "All files"]);
    assert_eq!(windows_default_extension(&filters), Some("png"));
    assert!(forwarded(&filters, FilterPlatform::MacOs).is_empty());
    assert_eq!(forwarded(&filters, FilterPlatform::Other), ["Images", "All files"]);
}

#[test]
fn a_leading_wildcard_filter_moves_behind_the_named_ones_on_windows() {
    let filters = [
        filter("All files", &["*"]),
        filter("Images", &["png", "jpg"]),
        filter("Anything", &["*", "txt"]),
        filter("Text", &["txt"]),
    ];
    assert_eq!(
        forwarded(&filters, FilterPlatform::Windows),
        ["Images", "Text", "All files", "Anything"]
    );
    assert_eq!(windows_default_extension(&filters), Some("png"));
    assert!(forwarded(&filters, FilterPlatform::MacOs).is_empty());
    assert_eq!(
        forwarded(&filters, FilterPlatform::Other),
        ["All files", "Images", "Anything", "Text"]
    );
}

#[test]
fn wildcard_filters_alone_are_dropped_on_windows_and_macos() {
    let filters = [filter("All files", &["*"]), filter("Anything", &["*", "txt"])];
    assert!(forwarded(&filters, FilterPlatform::Windows).is_empty());
    assert_eq!(windows_default_extension(&filters), None);
    assert!(forwarded(&filters, FilterPlatform::MacOs).is_empty());
    assert_eq!(forwarded(&filters, FilterPlatform::Other), ["All files", "Anything"]);
}

#[test]
fn a_wildcard_behind_the_first_extension_of_the_first_filter_stays_in_place_on_windows() {
    let filters = [filter("Images", &["png", "jpg", "*"]), filter("All files", &["*"])];
    assert_eq!(forwarded(&filters, FilterPlatform::Windows), ["Images", "All files"]);
    assert_eq!(windows_default_extension(&filters), Some("png"));
    assert!(forwarded(&filters, FilterPlatform::MacOs).is_empty());

    let later = [
        filter("Text", &["txt"]),
        filter("All files", &["*"]),
        filter("Images", &["png"]),
    ];
    assert_eq!(
        forwarded(&later, FilterPlatform::Windows),
        ["Text", "All files", "Images"]
    );
}
