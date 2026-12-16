use super::*;

#[test]
fn a_sound_file_is_decoded_by_the_codec_its_extension_names() {
    for (file, codec) in [
        ("step.wav", AudioCodec::Wav),
        ("rain.ogg", AudioCodec::Vorbis),
        ("RAIN.OGG", AudioCodec::Vorbis),
        ("voice.opus", AudioCodec::Opus),
        ("music.flac", AudioCodec::Flac),
        ("ui.qoa", AudioCodec::Qoa),
        ("old.mp3", AudioCodec::Mp3),
    ] {
        assert_eq!(codec_of(Path::new(file)).unwrap(), codec, "{file}");
    }
    let error = codec_of(Path::new("notes.txt")).unwrap_err();
    assert!(
        matches!(&error, PreviewOutputError::UnsupportedExtension(ext) if ext == "txt"),
        "{error}"
    );
    assert_eq!(error.to_string(), "'.txt' is not a sound file this editor plays.");
}

#[test]
fn an_unavailable_output_names_a_backend_this_platform_cannot_open() {
    let unopenable = if cfg!(target_os = "windows") {
        AudioBackend::CoreAudio
    } else {
        AudioBackend::Wasapi
    };
    let backend = |output: PreviewOutput| {
        output
            .engine(AudioMixerSettings::default())
            .world
            .resource::<AudioMixerSettings>()
            .output_backend
    };
    assert_eq!(backend(PreviewOutput::Unavailable), Some(unopenable));
    assert_eq!(backend(PreviewOutput::Device), None);
    assert_eq!(backend(PreviewOutput::Manual), None);
}
