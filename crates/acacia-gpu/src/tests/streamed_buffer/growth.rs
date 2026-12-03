use super::*;
use crate::test_helpers::backend::Fixture;

/// The size of the buffer `stream` hands out for `bytes`.
fn written(stream: &StreamedBuffer, gpu: &GpuDevice, bytes: &[u8]) -> u64 {
    stream.write(gpu, bytes, |_, _| {}).unwrap().size()
}

#[test]
fn a_copy_rounds_its_size_up_to_whole_words() {
    let fixture = Fixture::with_resources();
    let tiny = StreamedBuffer::new("tiny stream", BufferUsages::UNIFORM);
    assert_eq!(written(&tiny, &fixture.gpu, &[1]), 4);
    let odd = StreamedBuffer::new("odd stream", BufferUsages::UNIFORM);
    assert_eq!(written(&odd, &fixture.gpu, &[1; 6]), 8);
}

#[test]
fn a_copy_that_outgrows_its_buffer_at_least_doubles_it() {
    let fixture = Fixture::with_resources();
    let stream = StreamedBuffer::new("growing stream", BufferUsages::UNIFORM);
    assert_eq!(written(&stream, &fixture.gpu, &[1; 16]), 16);
    // Twenty bytes outgrow sixteen, and the copy doubles rather than fit them exactly.
    assert_eq!(written(&stream, &fixture.gpu, &[2; 20]), 32);
    // A hundred bytes are more than twice 32, and the copy takes what they need.
    assert_eq!(written(&stream, &fixture.gpu, &[3; 100]), 100);
    // Fewer bytes fit the copy as it is.
    assert_eq!(written(&stream, &fixture.gpu, &[4; 8]), 100);
}
