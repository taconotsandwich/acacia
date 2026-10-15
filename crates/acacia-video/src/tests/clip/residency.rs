use super::*;
use crate::test_allocation::measure_allocated_bytes;

#[test]
fn loading_owns_one_compressed_copy_and_clones_share_it_until_last_drop() {
    let small = padded_container(1024 * 1024);
    let (_, baseline) = measure_allocated_bytes(|| VideoClip::from_bytes(&small).unwrap());
    let mut input = padded_container(8 * 1024 * 1024);
    let input_len = input.len();
    let (clip, allocated) = measure_allocated_bytes(|| {
        VideoClipLoader
            .load(&input, &mut LoadContext::new(AssetId::new()))
            .unwrap()
    });
    let payload_growth = (input_len - small.len()) as u64;
    let measured_growth = allocated.saturating_sub(baseline);
    assert!(
        measured_growth >= payload_growth,
        "borrowed bytes must become owned"
    );
    assert!(
        measured_growth <= payload_growth + 256 * 1024,
        "load made extra large copies: {measured_growth} for {payload_growth} added bytes"
    );
    let weak = Arc::downgrade(clip.source());
    let (copies, clone_allocations) =
        measure_allocated_bytes(|| std::array::from_fn::<_, 4, _>(|_| clip.clone()));
    assert!(
        clone_allocations < 4096,
        "clones copied compressed payload: {clone_allocations}"
    );
    for copy in &copies {
        assert!(Arc::ptr_eq(copy.source(), clip.source()));
    }
    input.fill(0);
    drop(input);
    drop(clip);
    let retained = weak
        .upgrade()
        .expect("clones retain the compressed allocation");
    assert_eq!(retained.size(), input_len as u64);
    let mut signature = [0; 4];
    retained.read_at(0, &mut signature).unwrap();
    assert_eq!(signature, WEBM[..4]);
    assert!(copies[0].poster_frame().is_some());
    drop(retained);
    drop(copies);
    assert!(
        weak.upgrade().is_none(),
        "last clip drop must release its backing"
    );
    println!(
        "compressed residency: {input_len} bytes; load allocations={allocated}, baseline={baseline}, clone allocations={clone_allocations}"
    );
}

fn padded_container(size: usize) -> Vec<u8> {
    let mut bytes = WEBM.to_vec();
    let segment = bytes
        .windows(4)
        .position(|w| w == [0x18, 0x53, 0x80, 0x67])
        .unwrap();
    let size_at = segment + 4;
    assert_eq!(bytes[size_at].leading_zeros() + 1, 8);
    bytes.push(0xec); // EBML Void, after media; no decoded content changes.
    bytes.extend_from_slice(&((1u64 << 56) | size as u64).to_be_bytes());
    bytes.resize(bytes.len() + size, 0);
    let segment_size = (bytes.len() - size_at - 8) as u64;
    bytes[size_at..size_at + 8].copy_from_slice(&((1u64 << 56) | segment_size).to_be_bytes());
    bytes
}
