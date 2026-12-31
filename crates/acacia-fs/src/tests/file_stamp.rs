use super::*;
use std::fs::File;

fn set_modified(path: &Path, when: SystemTime) {
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

fn backdate(path: &Path, by: Duration) {
    set_modified(path, SystemTime::now() - by);
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn a_settled_file_that_stays_put_is_read_once() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("recents.toml");
    std::fs::write(&path, "a").unwrap();
    backdate(&path, Duration::from_secs(60));
    let mut stamp = None;
    assert_eq!(read_if_changed(&path, &mut stamp, read).as_deref(), Some("a"));
    assert_eq!(read_if_changed(&path, &mut stamp, read), None);
}

#[test]
fn a_rewritten_file_is_read_again() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("recents.toml");
    std::fs::write(&path, "a").unwrap();
    backdate(&path, Duration::from_secs(60));
    let mut stamp = None;
    read_if_changed(&path, &mut stamp, read);
    std::fs::write(&path, "b").unwrap();
    backdate(&path, Duration::from_secs(30));
    assert_eq!(read_if_changed(&path, &mut stamp, read).as_deref(), Some("b"));
}

#[test]
fn a_file_written_within_the_clock_resolution_is_read_every_time() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("recents.toml");
    let written = SystemTime::now() - Duration::from_secs(1);
    std::fs::write(&path, "a").unwrap();
    set_modified(&path, written);
    let mut stamp = None;
    read_if_changed(&path, &mut stamp, read);
    // Same length and, as on a coarse clock, the same time: only the age
    // tells that a second write may hide behind the first.
    std::fs::write(&path, "b").unwrap();
    set_modified(&path, written);
    assert_eq!(read_if_changed(&path, &mut stamp, read).as_deref(), Some("b"));
}

#[test]
fn a_missing_file_is_read_once_until_it_appears() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("recents.toml");
    let mut stamp = None;
    assert_eq!(read_if_changed(&path, &mut stamp, read).as_deref(), Some(""));
    assert_eq!(read_if_changed(&path, &mut stamp, read), None);
    std::fs::write(&path, "a").unwrap();
    assert_eq!(read_if_changed(&path, &mut stamp, read).as_deref(), Some("a"));
}

#[test]
fn a_time_settles_after_the_clock_resolution_and_never_in_the_future() {
    let written = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
    assert!(!is_settled(written, written));
    assert!(!is_settled(
        written,
        written + CLOCK_RESOLUTION - Duration::from_nanos(1)
    ));
    assert!(is_settled(written, written + CLOCK_RESOLUTION));
    assert!(!is_settled(written, written - Duration::from_secs(60)));
}
