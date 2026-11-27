use std::path::Path;

use super::*;

#[test]
fn opened_ago_says_how_long_ago_a_project_was_opened() {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let now = 1_000 * 365 * DAY;
    let cases = [
        (None, "Never opened"),
        (Some(now + DAY), "Just now"),
        (Some(now), "Just now"),
        (Some(now - 59), "Just now"),
        (Some(now - MINUTE), "1 minute ago"),
        (Some(now - 59 * MINUTE), "59 minutes ago"),
        (Some(now - HOUR), "1 hour ago"),
        (Some(now - 23 * HOUR), "23 hours ago"),
        (Some(now - DAY), "Yesterday"),
        (Some(now - 2 * DAY), "2 days ago"),
        (Some(now - 29 * DAY), "29 days ago"),
        (Some(now - 30 * DAY), "1 month ago"),
        (Some(now - 364 * DAY), "12 months ago"),
        (Some(now - 365 * DAY), "1 year ago"),
        (Some(now - 3 * 365 * DAY), "3 years ago"),
    ];
    for (opened, expected) in cases {
        assert_eq!(opened_ago(opened, now), expected, "{opened:?}");
    }
}

#[test]
fn tilde_path_writes_the_home_folder_as_a_tilde() {
    let home = Path::new("/Users/someone");
    let cases = [
        ("/Users/someone", "~"),
        ("/Users/someone/Games/alpha", "~/Games/alpha"),
        ("/Users/someone-else/alpha", "/Users/someone-else/alpha"),
        ("/Volumes/alpha", "/Volumes/alpha"),
    ];
    for (path, expected) in cases {
        assert_eq!(tilde_path(Path::new(path), Some(home)), expected);
    }
    assert_eq!(
        tilde_path(Path::new("/Users/someone/alpha"), None),
        "/Users/someone/alpha"
    );
}
