use super::*;

#[test]
fn fnv1a64_matches_reference_vectors_and_streams_identically() {
    assert_eq!(fnv1a64(b"hello"), 0xa430_d846_80aa_bd0b);
    assert_ne!(fnv1a64(b"hello"), fnv1a64(b"olleh"));

    let mut streamed = Fnv1a64::new();
    streamed.update(b"hel");
    streamed.update(b"lo");
    assert_eq!(streamed.finish(), fnv1a64(b"hello"));
}

#[test]
fn fnv1a32_matches_reference_vectors() {
    assert_eq!(fnv1a32(b""), 0x811c_9dc5);
    assert_eq!(fnv1a32(b"hello"), 0x4f9f_2cab);
    assert_ne!(fnv1a32(b"hello"), fnv1a32(b"olleh"));
}
