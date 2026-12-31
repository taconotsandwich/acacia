use super::*;

#[test]
fn macos_and_windows_omit_filters_when_any_filter_contains_star_wildcard() {
    let specific = vec![FileDialogFilter {
        name: "Images".to_owned(),
        extensions: vec!["png".to_owned(), "jpg".to_owned()],
    }];
    assert_eq!(rfd_filters(&specific, false), specific.as_slice());
    assert_eq!(rfd_filters(&specific, true), specific.as_slice());

    let with_wildcard = vec![
        FileDialogFilter {
            name: "Images".to_owned(),
            extensions: vec!["png".to_owned()],
        },
        FileDialogFilter {
            name: "All files".to_owned(),
            extensions: vec!["*".to_owned()],
        },
    ];
    assert_eq!(rfd_filters(&with_wildcard, false), with_wildcard.as_slice());
    assert!(rfd_filters(&with_wildcard, true).is_empty());
}
