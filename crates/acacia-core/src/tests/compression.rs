use super::*;

#[test]
fn every_compression_round_trips_through_its_tag() {
    for (tag, compression, name) in [
        (0, PackCompression::None, "none"),
        (1, PackCompression::Lz4, "lz4"),
        (2, PackCompression::Zstd, "zstd"),
    ] {
        assert_eq!(compression.to_tag(), tag);
        assert_eq!(PackCompression::from_tag(tag), Some(compression));
        assert_eq!(compression.as_str(), name);
    }
    assert_eq!(PackCompression::default(), PackCompression::Zstd);
}

#[test]
fn an_unknown_tag_decodes_to_none() {
    assert_eq!(PackCompression::from_tag(3), None);
    assert_eq!(PackCompression::from_tag(u8::MAX), None);
}
