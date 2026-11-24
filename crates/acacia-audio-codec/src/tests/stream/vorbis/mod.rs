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

#[test]
fn file_and_memory_streams_decode_incrementally_and_seek_exactly() {
    let bytes = include_bytes!("../fixtures/tone.ogg");
    let mut memory = VorbisDecoder::new(bytes).unwrap();
    assert_eq!(memory.total_frames(), Some(22_050));
    let mut expected = vec![0.0; 44_100];
    assert_eq!(memory.decode(&mut expected, 22_050).unwrap(), 22_050);
    let path =
        std::env::temp_dir().join(format!("acacia-vorbis-{}.ogg", acacia_core::AssetId::new()));
    std::fs::write(&path, bytes).unwrap();
    let mut file = VorbisDecoder::from_source(StreamSource::Path(path.clone().into())).unwrap();
    let mut actual = Vec::new();
    let mut chunk = [0.0; 194];
    loop {
        let frames = file.decode(&mut chunk, 97).unwrap();
        if frames == 0 {
            break;
        }
        actual.extend_from_slice(&chunk[..frames * 2]);
    }
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(actual, expected, "sample {index}");
    }
    for position in [15_001, 0, 2049] {
        assert_eq!(file.seek(position).unwrap(), position);
        assert_eq!(file.decode(&mut chunk, 97).unwrap(), 97);
        assert_eq!(
            &chunk,
            &expected[position as usize * 2..position as usize * 2 + 194]
        );
    }
    drop(file);
    std::fs::remove_file(path).unwrap();
}
