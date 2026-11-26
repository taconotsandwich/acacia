use std::io::{BufReader, Cursor};

use super::*;

#[test]
fn actual_file_open_read_seek_and_open_failure_are_measured() {
    let path = std::env::temp_dir().join(format!(
        "acacia-stream-io-{}-{}.bin",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&path, [7; 32]).unwrap();
    let scope = IoMeasure::start();
    let mut reader = MeasuredReader::open(&path).unwrap();
    let mut data = [0; 8];
    reader.read_exact(&mut data).unwrap();
    reader.seek(SeekFrom::Start(0)).unwrap();
    drop(reader);
    let cost = scope.finish();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(data, [7; 8]);
    assert_eq!((cost.calls, cost.bytes), (3, 8));

    let scope = IoMeasure::start();
    assert!(MeasuredReader::open(&path).is_err());
    let failed = scope.finish();
    assert_eq!((failed.calls, failed.bytes), (1, 0));
}

#[test]
fn buffer_hits_are_not_filesystem_calls_and_scopes_do_not_leak() {
    let mut reader = BufReader::with_capacity(16, MeasuredReader(Cursor::new([1; 32])));
    let scope = IoMeasure::start();
    let mut first = [0; 4];
    reader.read_exact(&mut first).unwrap();
    reader.read_exact(&mut first).unwrap();
    let cost = scope.finish();
    assert_eq!((cost.calls, cost.bytes), (1, 16));
    assert_eq!(first, [1; 4]);
    assert!(CURRENT.get().is_none());

    // Remaining buffered bytes do not count in the next measurement either.
    let scope = IoMeasure::start();
    reader.read_exact(&mut first).unwrap();
    assert_eq!(scope.finish().calls, 0);
}

#[test]
fn seeks_failed_operations_and_nested_scopes_are_accounted_once() {
    let scope = IoMeasure::start();
    let mut reader = MeasuredReader(Cursor::new([0; 16]));
    reader.seek(SeekFrom::Start(4)).unwrap();
    let child = IoMeasure::start();
    assert!(reader.seek(SeekFrom::Current(-5)).is_err());
    let child = child.finish();
    assert_eq!((child.calls, child.bytes), (1, 0));
    let total = scope.finish();
    assert_eq!((total.calls, total.bytes), (2, 0));
    assert!(total.elapsed >= child.elapsed);
    assert!(CURRENT.get().is_none());
}

#[test]
fn dropping_a_scope_restores_its_parent_and_threads_are_independent() {
    let scope = IoMeasure::start();
    {
        let _child = IoMeasure::start();
        let mut reader = MeasuredReader(Cursor::new([0; 4]));
        reader.read_exact(&mut [0; 4]).unwrap();
    }
    let other = std::thread::spawn(|| {
        assert!(CURRENT.get().is_none());
        let scope = IoMeasure::start();
        let mut reader = MeasuredReader(Cursor::new([0; 8]));
        reader.read_exact(&mut [0; 8]).unwrap();
        scope.finish()
    })
    .join()
    .unwrap();
    assert_eq!((other.calls, other.bytes), (1, 8));
    let current = scope.finish();
    assert_eq!((current.calls, current.bytes), (1, 4));
}

#[test]
fn file_calls_are_accounted_across_nested_scopes_and_reset_after_finishing() {
    let scope = IoMeasure::start();
    let value = measured(|| Ok([7; 4]), |bytes| bytes.len() as u64).unwrap();
    assert_eq!(value, [7; 4]);

    let child = IoMeasure::start();
    measured(|| Ok(()), |_| 0).unwrap();
    let child = child.finish();
    assert_eq!((child.calls, child.bytes, child.max_read_bytes), (1, 0, 0));

    let io = scope.finish();
    assert_eq!((io.calls, io.bytes, io.max_read_bytes), (2, 4, 4));
    assert!(CURRENT.get().is_none());

    let empty = IoMeasure::start().finish();
    assert_eq!((empty.calls, empty.bytes, empty.max_read_bytes), (0, 0, 0));
    assert!(CURRENT.get().is_none());
}
