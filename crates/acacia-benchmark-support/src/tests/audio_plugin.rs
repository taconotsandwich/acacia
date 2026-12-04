use super::*;

/// A fixture whose unload log holds `log`, or that has not unloaded yet.
fn fixture_with_log(log: Option<&str>) -> AudioPluginFixture {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("unloaded.txt");
    if let Some(log) = log {
        std::fs::write(&path, log).unwrap();
    }
    AudioPluginFixture {
        path: directory.path().join("processor.so"),
        log: path,
        _directory: directory,
    }
}

#[test]
fn counts_read_one_row_per_unload() {
    let fixture = fixture_with_log(Some("1 1 1 2\n3 2 1 4\n"));
    assert_eq!(fixture.counts(), [[1, 1, 1, 2], [3, 2, 1, 4]]);
}

#[test]
fn counts_are_empty_before_the_library_unloads() {
    assert_eq!(fixture_with_log(None).counts(), Vec::<[u32; 4]>::new());
}
