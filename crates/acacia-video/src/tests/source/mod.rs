use super::*;

const BYTES: &[u8] = b"0123456789";

fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!("acacia-video-source-{name}"));
    std::fs::write(&path, bytes).expect("write fixture");
    path
}

fn read(source: &dyn VideoSource, offset: u64, len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len];
    let count = source.read_at(offset, &mut buf).expect("read");
    buf.truncate(count);
    buf
}

#[test]
fn memory_and_file_sources_read_the_same_ranges() {
    let path = temp_file("same-ranges", BYTES);
    let file = FileSource::open(&path).expect("open");
    let memory = MemorySource::new(BYTES);

    for (offset, len) in [(0, 10), (0, 4), (3, 4), (9, 1), (6, 99)] {
        assert_eq!(
            read(file.as_ref(), offset, len),
            read(memory.as_ref(), offset, len),
            "offset {offset} len {len}"
        );
    }
    assert_eq!(file.size(), memory.size());
    std::fs::remove_file(&path).ok();
}

#[test]
fn reading_past_the_end_reports_no_bytes_rather_than_failing() {
    // A demuxer probing for a trailing index runs off the end routinely, so
    // this is an ordinary answer and not an error.
    let path = temp_file("past-end", BYTES);
    let file = FileSource::open(&path).expect("open");
    let memory = MemorySource::new(BYTES);

    for source in [file.as_ref() as &dyn VideoSource, memory.as_ref()] {
        assert!(read(source, 10, 4).is_empty(), "exactly at the end");
        assert!(read(source, 4_096, 4).is_empty(), "well past the end");
    }
    std::fs::remove_file(&path).ok();
}

#[test]
fn a_short_read_at_the_tail_returns_what_is_there() {
    let memory = MemorySource::new(BYTES);
    assert_eq!(read(memory.as_ref(), 8, 16), b"89".to_vec());
}

#[test]
fn only_a_file_source_offers_a_path() {
    // The path is an escape hatch for backends that cannot take a byte range,
    // so a source that has none must say so rather than inventing one.
    let path = temp_file("offers-path", BYTES);
    let file = FileSource::open(&path).expect("open");
    assert_eq!(file.path(), Some(path.as_path()));
    assert_eq!(MemorySource::new(BYTES).path(), None);
    std::fs::remove_file(&path).ok();
}

#[test]
fn an_empty_or_missing_file_is_rejected_at_open() {
    let empty = temp_file("empty", b"");
    assert!(
        matches!(FileSource::open(&empty), Err(VideoError::Empty)),
        "an empty container has no frames to find"
    );
    std::fs::remove_file(&empty).ok();

    let missing = std::env::temp_dir().join("acacia-video-source-absent");
    std::fs::remove_file(&missing).ok();
    assert!(matches!(
        FileSource::open(&missing),
        Err(VideoError::Decode(_))
    ));
}

#[test]
fn a_directory_is_not_a_video_source() {
    let error = FileSource::open(&std::env::temp_dir());
    assert!(matches!(error, Err(VideoError::Unsupported(_))));
}

#[test]
fn directories_with_container_extensions_are_rejected_before_opening() {
    let root = tempfile::tempdir().unwrap();
    for name in ["clip.mp4", "clip.av1"] {
        let path = root.path().join(name);
        std::fs::create_dir(&path).unwrap();
        assert!(matches!(
            FileSource::open(&path),
            Err(VideoError::Unsupported(_))
        ));
    }
}
