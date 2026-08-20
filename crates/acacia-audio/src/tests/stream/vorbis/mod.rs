use super::*;

#[test]
fn invalid_bytes_error() {
    let garbage = b"this is not an ogg vorbis file at all";
    let result = VorbisDecoder::new(garbage);
    assert!(result.is_err());
}

#[test]
fn vorbis_loader_extensions() {
    let loader = VorbisLoader;
    assert_eq!(loader.extensions(), &["ogg"]);
}
