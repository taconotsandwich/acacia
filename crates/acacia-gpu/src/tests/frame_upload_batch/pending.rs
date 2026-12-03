use super::*;
use crate::test_helpers::backend::Fixture;

fn buffer(fixture: &Fixture, buffers: &mut BufferStore) -> GpuBufferId {
    buffers.create(
        &fixture.gpu,
        &BufferDescriptor::labeled("pending frame upload", 16, BufferUsages::COPY_DST),
    )
}

#[test]
fn a_batch_holds_its_writes_until_it_is_cleared() {
    let fixture = Fixture::with_resources();
    let mut buffers = BufferStore::new();
    let handle = buffer(&fixture, &mut buffers);
    let mut batch = FrameUploadBatch::new();
    assert!(batch.is_empty());

    batch.write(&buffers, handle, 0, &[1; 16]).unwrap();
    assert!(!batch.is_empty());
    assert_eq!(batch.pending_write_count(), 1);

    batch.clear();
    assert!(batch.is_empty());
    assert_eq!(batch.pending_write_count(), 0);
}

#[test]
fn a_pending_write_matches_only_the_same_bytes_at_the_same_offset() {
    let fixture = Fixture::with_resources();
    let mut buffers = BufferStore::new();
    let written = buffer(&fixture, &mut buffers);
    let other = buffer(&fixture, &mut buffers);
    let (written, other) = (
        buffers.get(written).unwrap().clone(),
        buffers.get(other).unwrap().clone(),
    );
    let mut batch = FrameUploadBatch::new();
    batch.write_buffer(&written, 4, &[1, 2, 3, 4]);

    assert_eq!(batch.pending_write_matches(&written, 4, &[1, 2, 3, 4]), Some(true));
    assert_eq!(batch.pending_write_matches(&written, 4, &[1, 2, 3, 5]), Some(false));
    assert_eq!(batch.pending_write_matches(&written, 6, &[3, 4]), Some(false));
    assert_eq!(batch.pending_write_matches(&written, 0, &[0; 4]), None);
    assert_eq!(batch.pending_write_matches(&written, 8, &[0; 4]), None);
    assert_eq!(batch.pending_write_matches(&other, 4, &[1, 2, 3, 4]), None);

    batch.write_buffer(&written, 0, &[9; 6]);
    assert_eq!(
        batch.pending_write_matches(&written, 4, &[1, 2, 3, 4]),
        Some(false),
        "the last overlapping write decides"
    );
}
