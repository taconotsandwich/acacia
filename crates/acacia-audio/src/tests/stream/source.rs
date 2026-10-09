use super::*;
use crate::stream::io::IoMeasure;
use std::io::SeekFrom;

#[cfg(any(
    feature = "wav",
    feature = "vorbis",
    feature = "flac",
    feature = "mp3",
    feature = "opus",
    feature = "qoa"
))]
#[path = "source/codecs.rs"]
mod codecs;

#[test]
fn live_file_read_limits_preserve_cached_bytes_positions_and_reopened_readers() {
    let bytes: Vec<u8> = (0..65_536).map(|index| (index % 251) as u8).collect();
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), &bytes).unwrap();
    let limit = ReadLimit::new(1024, None).unwrap();
    let source = DecoderSource::new(StreamSource::Path(file.path().into()), limit.clone());
    let mut reader = source.open().unwrap();
    let scope = IoMeasure::start();
    let mut prefix = [0; 63];
    reader.read_exact(&mut prefix).unwrap();
    let cost = scope.finish();
    assert_eq!(
        (cost.calls, cost.bytes, cost.max_read_bytes),
        (1, 1024, 1024)
    );
    assert_eq!(prefix, bytes[..63]);

    limit.set(256);
    let scope = IoMeasure::start();
    let mut cached = [0; 961];
    reader.read_exact(&mut cached).unwrap();
    assert_eq!(scope.finish().calls, 0);
    assert_eq!(cached, bytes[63..1024]);

    let scope = IoMeasure::start();
    let mut chunk = [0; 4096];
    reader.read_exact(&mut chunk).unwrap();
    let cost = scope.finish();
    assert_eq!(
        (cost.calls, cost.bytes, cost.max_read_bytes),
        (16, 4096, 256)
    );
    assert_eq!(chunk, bytes[1024..5120]);

    limit.set(2048);
    let scope = IoMeasure::start();
    reader.read_exact(&mut chunk).unwrap();
    let cost = scope.finish();
    assert_eq!(
        (cost.calls, cost.bytes, cost.max_read_bytes),
        (2, 4096, 2048)
    );
    assert_eq!(chunk, bytes[5120..9216]);
    assert_eq!(reader.seek(SeekFrom::Start(101)).unwrap(), 101);
    reader.read_exact(&mut prefix).unwrap();
    assert_eq!(prefix, bytes[101..164]);

    limit.set(512);
    let scope = IoMeasure::start();
    let mut reopened = source.open().unwrap();
    reopened.read_exact(&mut chunk).unwrap();
    let cost = scope.finish();
    assert_eq!(cost.max_read_bytes, 512);
    assert_eq!(chunk, bytes[..4096]);
}

#[test]
fn memory_readers_keep_their_pcm_and_do_not_report_filesystem_io() {
    let bytes: Arc<[u8]> = (0..16_384).map(|index| (index % 251) as u8).collect();
    let limit = ReadLimit::new(256, None).unwrap();
    let source = DecoderSource::new(StreamSource::Bytes(bytes.clone()), limit.clone());
    let scope = IoMeasure::start();
    let mut reader = source.open().unwrap();
    let mut output = vec![0; 8192];
    reader.read_exact(&mut output).unwrap();
    assert_eq!(output, bytes[..8192]);
    limit.set(1024);
    reader.seek(SeekFrom::Start(100)).unwrap();
    reader.read_exact(&mut output).unwrap();
    assert_eq!(output, bytes[100..8292]);
    let cost = scope.finish();
    assert_eq!((cost.calls, cost.bytes, cost.max_read_bytes), (0, 0, 0));
}

#[path = "source/memory.rs"]
mod memory;
