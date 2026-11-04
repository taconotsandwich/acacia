//! Conversion profiles: what an encoder writes must read back through the
//! runtime as the profile asked, and a failure must leave the last import alone.

use std::f64::consts::TAU;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use acacia_asset::{ImportRole, ImportTarget};
use acacia_audio::channels::{ChannelMixMatrix, SpeakerLayout};
use acacia_audio::stream::decoder::open_bytes;
use acacia_audio::stream::wav::WavLoader;
use acacia_audio::{
    AudioClipData, AudioConversionProfile, AudioConversionSettings, AudioConversionTarget,
};
use acacia_core::Asset;
use acacia_loader::{AssetLoader, LoadContext};

use super::*;

const PROFILE_FILE: &str = "audio/voice.acaciadata";

/// Each channel sweeps its own pitch, so a dropped or swapped channel shows, and
/// no shift lines the sweep up with itself the way a whole period would a tone.
fn tone(seconds: f64, channel: usize) -> f32 {
    let hz = 330.0 * (channel as f64 + 1.0);
    (0.5 * (TAU * hz * (seconds + seconds * seconds / 2.0)).sin()) as f32
}

/// One second of 16-bit PCM, so a clip's frame count equals its rate.
fn tone_wav(rate: u32, channels: u16) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut out = Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(&mut out, spec).unwrap();
    for frame in 0..rate {
        for channel in 0..usize::from(channels) {
            let sample = tone(f64::from(frame) / f64::from(rate), channel);
            writer
                .write_sample((f64::from(sample) * 32768.0).round() as i16)
                .unwrap();
        }
    }
    writer.finalize().unwrap();
    out.into_inner()
}

fn profile(settings: AudioConversionSettings) -> AudioConversionProfile {
    AudioConversionProfile {
        name: "voice".into(),
        settings,
        targets: Vec::new(),
    }
}

fn converted_settings(load_type: &str, reference: &str) -> ImporterSettings {
    let mut values = settings(load_type, 2.0).values().clone();
    values.insert(
        "conversion_profile".into(),
        ImporterSettingValue::String(reference.into()),
    );
    ImporterSettings::new(values).unwrap()
}

/// A project on disk: one source clip and one profile document in its source
/// form, the way a writer saves it.
struct Project {
    root: PathBuf,
    cache: PathBuf,
    source: PathBuf,
    asset_id: AssetId,
}

impl Project {
    fn new(file_name: &str, source: &[u8], profile: &AudioConversionProfile) -> Self {
        let project = Self::without_profile(file_name, source);
        project.write_profile(profile);
        project
    }

    fn without_profile(file_name: &str, source: &[u8]) -> Self {
        let root = make_temp_dir();
        let source_path = root.join(file_name);
        fs::write(&source_path, source).unwrap();
        Self {
            cache: make_temp_dir(),
            source: source_path,
            root,
            asset_id: AssetId::new(),
        }
    }

    fn write_profile(&self, profile: &AudioConversionProfile) {
        self.write_profile_text(&format!(
            "type = \"{}\"\n{}",
            AudioConversionProfile::TYPE_NAME,
            toml::to_string(profile).unwrap()
        ));
    }

    fn write_profile_text(&self, text: &str) {
        let path = self.root.join(PROFILE_FILE);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn import(
        &self,
        settings: ImporterSettings,
        target: ImportTarget,
    ) -> Result<PathBuf, AssetRegistryError> {
        let ctx = crate::test_support::execute_request_for(
            self.asset_id,
            self.source.to_string_lossy().into_owned(),
            self.cache.to_string_lossy().into_owned(),
            self.root
                .canonicalize()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            settings,
            target,
        );
        let result = AudioImporter.execute(&ctx, &mut ())?;
        Ok(PathBuf::from(&result.outputs[0].output_path))
    }

    fn import_with(&self, load_type: &str) -> Result<PathBuf, AssetRegistryError> {
        self.import(
            converted_settings(load_type, PROFILE_FILE),
            ImportTarget::default(),
        )
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
        fs::remove_dir_all(&self.cache).ok();
    }
}

fn read_imported(path: &Path) -> ImportedAudioBytes {
    parse_imported_audio(&fs::read(path).unwrap())
        .unwrap()
        .unwrap()
}

fn import_error(project: &Project) -> String {
    project.import_with("buffer").unwrap_err().to_string()
}

fn rms_distance(left: &[f32], right: &[f32]) -> f32 {
    assert_eq!(left.len(), right.len());
    let sum: f64 = left
        .iter()
        .zip(right)
        .map(|(left, right)| f64::from(left - right).powi(2))
        .sum();
    (sum / left.len() as f64).sqrt() as f32
}

fn decode_to_end(decoder: &mut dyn acacia_audio::AudioDecoder) -> Vec<f32> {
    let width = usize::from(decoder.channels());
    let mut block = vec![0.0; 4_096 * width];
    let mut pcm = Vec::new();
    loop {
        let frames = decoder.decode(&mut block, 4_096).unwrap();
        if frames == 0 {
            return pcm;
        }
        pcm.extend_from_slice(&block[..frames * width]);
    }
}

/// The tone as `frames` frames of `channels` at `rate`, folded from the source's
/// channels by the mixer's own matrix.
fn expected_tone(frames: usize, rate: u32, source_channels: u16, channels: u16) -> Vec<f32> {
    let matrix = ChannelMixMatrix::for_layouts(
        &SpeakerLayout::for_channels(source_channels).unwrap(),
        &SpeakerLayout::for_channels(channels).unwrap(),
    );
    let mut input = vec![0.0; usize::from(source_channels)];
    let mut output = vec![0.0; usize::from(channels)];
    let mut pcm = Vec::with_capacity(frames * usize::from(channels));
    for frame in 0..frames {
        let seconds = frame as f64 / f64::from(rate);
        for (channel, sample) in input.iter_mut().enumerate() {
            *sample = tone(seconds, channel);
        }
        matrix.process(&input, &mut output).unwrap();
        pcm.extend_from_slice(&output);
    }
    pcm
}

struct Case {
    codec: AudioCodec,
    channels: Option<u16>,
    sample_rate: Option<u32>,
    source_rate: u32,
    source_channels: u16,
    /// What the runtime decodes: Opus always runs at 48 kHz.
    decoded_rate: u32,
    decoded_channels: u16,
    /// Largest RMS distance from the sweep, full scale being 1: about three times
    /// what each codec measured, with 16-bit quantization of the source its floor.
    tone_error: f32,
}

fn cases() -> Vec<Case> {
    let case = |codec, channels, sample_rate, source_rate, source_channels, decoded: (u32, u16)| {
        let tone_error = match codec {
            AudioCodec::Wav | AudioCodec::Flac => 3e-5,
            AudioCodec::Qoa => 4e-3,
            AudioCodec::Opus => 1e-2,
            AudioCodec::Mp3 => 2e-4,
            AudioCodec::Vorbis => unreachable!("Vorbis has no encoder"),
        };
        Case {
            codec,
            channels,
            sample_rate,
            source_rate,
            source_channels,
            decoded_rate: decoded.0,
            decoded_channels: decoded.1,
            tone_error,
        }
    };
    vec![
        case(AudioCodec::Wav, None, None, 44_100, 2, (44_100, 2)),
        case(
            AudioCodec::Wav,
            Some(1),
            Some(22_050),
            44_100,
            2,
            (22_050, 1),
        ),
        case(AudioCodec::Flac, None, None, 44_100, 2, (44_100, 2)),
        case(
            AudioCodec::Flac,
            Some(1),
            Some(16_000),
            48_000,
            2,
            (16_000, 1),
        ),
        case(AudioCodec::Qoa, None, None, 44_100, 2, (44_100, 2)),
        case(
            AudioCodec::Qoa,
            Some(1),
            Some(22_050),
            48_000,
            2,
            (22_050, 1),
        ),
        case(AudioCodec::Opus, None, None, 48_000, 2, (48_000, 2)),
        // A source outside the Opus set encodes at the rate Opus decodes at.
        case(AudioCodec::Opus, None, None, 44_100, 1, (48_000, 1)),
        case(
            AudioCodec::Opus,
            Some(1),
            Some(24_000),
            48_000,
            2,
            (48_000, 1),
        ),
        case(AudioCodec::Mp3, None, None, 44_100, 2, (44_100, 2)),
        case(
            AudioCodec::Mp3,
            Some(1),
            Some(22_050),
            44_100,
            2,
            (22_050, 1),
        ),
        case(AudioCodec::Mp3, None, Some(32_000), 48_000, 1, (32_000, 1)),
    ]
}

#[test]
fn every_encodable_profile_decodes_through_the_runtime() {
    for case in cases() {
        let label = format!(
            "{:?} {:?} channels {:?} Hz from {} channels at {} Hz",
            case.codec, case.channels, case.sample_rate, case.source_channels, case.source_rate
        );
        let project = Project::new(
            "clip.wav",
            &tone_wav(case.source_rate, case.source_channels),
            &profile(AudioConversionSettings {
                codec: case.codec,
                channels: case.channels,
                sample_rate: case.sample_rate,
                quality: 0.75,
            }),
        );
        let output = project.import_with("buffer").unwrap();
        let imported = read_imported(&output);
        let frames = u64::from(case.decoded_rate);

        assert_eq!(imported.codec, case.codec, "{label}");
        assert_eq!(imported.channels, case.decoded_channels, "{label}");
        assert_eq!(imported.sample_rate, case.decoded_rate, "{label}");
        assert_eq!(imported.frames, frames, "{label}");

        let mut decoder = open_bytes(case.codec, &imported.encoded)
            .unwrap_or_else(|error| panic!("{label}: {error}"));
        assert_eq!(decoder.channels(), case.decoded_channels, "{label}");
        assert_eq!(decoder.sample_rate(), case.decoded_rate, "{label}");
        assert_eq!(decoder.total_frames(), Some(frames), "{label}");
        let linear = decode_to_end(decoder.as_mut());
        let width = usize::from(case.decoded_channels);
        assert_eq!(linear.len(), frames as usize * width, "{label}");

        // The edges hold each codec's start and end transients, which is not
        // what this measures. A clip that came back shifted fails here.
        let expected = expected_tone(
            frames as usize,
            case.decoded_rate,
            case.source_channels,
            case.decoded_channels,
        );
        let (start, end) = (frames as usize / 8 * width, frames as usize * 7 / 8 * width);
        let tone_error = rms_distance(&linear[start..end], &expected[start..end]);
        assert!(
            tone_error < case.tone_error,
            "{label}: tone error {tone_error}"
        );

        let position = frames / 2 + 17;
        assert_eq!(decoder.seek(position).unwrap(), position, "{label}");
        let mut after_seek = vec![0.0; 2_048 * width];
        let mut filled = 0;
        while filled < 2_048 {
            let decoded = decoder
                .decode(&mut after_seek[filled * width..], 2_048 - filled)
                .unwrap();
            assert_ne!(decoded, 0, "{label}: ended after a seek");
            filled += decoded;
        }
        let from = position as usize * width;
        assert!(
            after_seek == linear[from..from + after_seek.len()],
            "{label}: decoding after a seek differs from decoding through"
        );
    }
}

/// The catalog picks a loader by the source's extension, so a `.wav` source
/// converted to anything still arrives at `WavLoader`.
#[test]
fn a_converted_clip_loads_through_the_loader_its_source_extension_picks() {
    for codec in [
        AudioCodec::Wav,
        AudioCodec::Flac,
        AudioCodec::Qoa,
        AudioCodec::Opus,
        AudioCodec::Mp3,
    ] {
        let project = Project::new(
            "clip.wav",
            &tone_wav(48_000, 2),
            &profile(AudioConversionSettings {
                codec,
                ..AudioConversionSettings::default()
            }),
        );

        let buffered = fs::read(project.import_with("buffer").unwrap()).unwrap();
        let clip = WavLoader
            .load(&buffered, &mut LoadContext::new(AssetId::new()))
            .unwrap_or_else(|error| panic!("{codec:?}: {error:?}"));
        assert_eq!((clip.sample_rate, clip.channels), (48_000, 2), "{codec:?}");
        assert_eq!(clip.frames, 48_000, "{codec:?}");
        assert!((clip.duration - 1.0).abs() < 1e-9, "{codec:?}");
        let AudioClipData::Buffer(samples) = &clip.data else {
            panic!("{codec:?} buffer import must load as a buffer");
        };
        assert_eq!(samples.len(), 96_000, "{codec:?}");

        let streaming = fs::read(project.import_with("streaming").unwrap()).unwrap();
        let clip = WavLoader
            .load(&streaming, &mut LoadContext::new(AssetId::new()))
            .unwrap_or_else(|error| panic!("{codec:?}: {error:?}"));
        assert_eq!(clip.frames, 48_000, "{codec:?}");
        let AudioClipData::Streaming {
            codec: clip_codec,
            encoded: Some(encoded),
            ..
        } = &clip.data
        else {
            panic!("{codec:?} streaming import must load still encoded");
        };
        assert_eq!(*clip_codec, codec);
        let mut decoder = open_bytes(*clip_codec, encoded).unwrap();
        assert_eq!(decode_to_end(decoder.as_mut()).len(), 96_000, "{codec:?}");
    }
}

#[test]
fn a_clip_without_a_profile_imports_byte_identically() {
    let wav = generate_wav_bytes(48_000, 2, 256);
    let mp3 = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../acacia-audio/src/tests/stream/fixtures/tone-vbr-id3.mp3"
    ));
    for (file_name, source) in [
        ("clip.wav", wav.as_slice()),
        ("clip.flac", TONE_FLAC),
        ("clip.opus", TONE_OPUS),
        ("clip.qoa", TONE_QOA),
        ("clip.ogg", TONE_VORBIS),
        ("clip.mp3", mp3.as_slice()),
    ] {
        let metadata = probe(source).unwrap();
        let mut expected = Vec::new();
        write_imported_audio_header(
            metadata.codec,
            AudioClipLoadType::Buffer,
            metadata.sample_rate,
            metadata.channels,
            metadata.total_frames.unwrap(),
            source.len(),
            None,
            &mut expected,
        )
        .unwrap();
        expected.extend_from_slice(source);

        let project = Project::without_profile(file_name, source);
        for settings in [
            settings("buffer", 2.0),
            converted_settings("buffer", ""),
            default_buffer_settings(),
        ] {
            let output = project.import(settings, ImportTarget::default()).unwrap();
            assert_eq!(fs::read(output).unwrap(), expected, "{file_name}");
        }
    }
}

fn default_buffer_settings() -> ImporterSettings {
    let mut values = default_settings().values().clone();
    values.insert(
        "load_type".into(),
        ImporterSettingValue::String("buffer".into()),
    );
    ImporterSettings::new(values).unwrap()
}

#[test]
fn a_failed_conversion_keeps_the_previous_artifact() {
    let project = Project::new(
        "clip.wav",
        &tone_wav(44_100, 2),
        &profile(AudioConversionSettings {
            codec: AudioCodec::Qoa,
            ..AudioConversionSettings::default()
        }),
    );
    let output = project.import_with("buffer").unwrap();
    let previous = fs::read(&output).unwrap();

    // Each breaks at a later stage: the document, its settings, then the
    // settings once resolved against this source.
    project.write_profile_text("type = ");
    assert!(import_error(&project).contains("cannot parse"));
    project.write_profile(&profile(AudioConversionSettings {
        codec: AudioCodec::Mp3,
        channels: Some(3),
        ..AudioConversionSettings::default()
    }));
    assert!(import_error(&project).contains("mp3"));
    project.write_profile(&profile(AudioConversionSettings {
        codec: AudioCodec::Opus,
        sample_rate: Some(44_100),
        ..AudioConversionSettings::default()
    }));
    assert!(import_error(&project).contains("opus"));
    fs::remove_file(project.root.join(PROFILE_FILE)).unwrap();
    assert!(import_error(&project).contains("cannot read"));

    assert_eq!(fs::read(&output).unwrap(), previous);
}

#[test]
fn a_build_target_with_an_override_gets_the_override() {
    let mut document = profile(AudioConversionSettings {
        codec: AudioCodec::Qoa,
        ..AudioConversionSettings::default()
    });
    document.targets.push(AudioConversionTarget {
        target: "android".into(),
        settings: AudioConversionSettings {
            codec: AudioCodec::Opus,
            channels: Some(1),
            sample_rate: Some(24_000),
            quality: 0.25,
        },
    });
    let project = Project::new("clip.wav", &tone_wav(44_100, 2), &document);
    let import_for = |platform: &str| {
        let target = ImportTarget::standard(platform, ImportRole::Client).unwrap();
        read_imported(
            &project
                .import(converted_settings("buffer", PROFILE_FILE), target)
                .unwrap(),
        )
    };

    let android = import_for("android");
    assert_eq!(android.codec, AudioCodec::Opus);
    assert_eq!(android.channels, 1);

    let linux = import_for("linux");
    assert_eq!(linux.codec, AudioCodec::Qoa);
    assert_eq!((linux.sample_rate, linux.channels), (44_100, 2));
}

fn analyze(reference: &str) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
    let source_key = acacia_asset::AssetKey::project("assets/music.wav").unwrap();
    let asset_id = source_key.deterministic_id();
    let request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        "/project/assets/music.wav",
        "/project/assets",
        converted_settings("buffer", reference),
        ImportTarget::default(),
        [(source_key, asset_id)].into_iter().collect(),
    )
    .unwrap();
    AudioImporter.analyze(&request)
}

#[test]
fn analysis_declares_the_profile_so_editing_it_reimports() {
    assert_eq!(
        analyze(PROFILE_FILE).unwrap().source_inputs(),
        [PathBuf::from("/project/assets").join(PROFILE_FILE)]
    );
    assert!(analyze("").unwrap().source_inputs().is_empty());
    for escaping in ["../secret.acaciadata", "/etc/profile", "audio/../../x"] {
        let error = analyze(escaping).unwrap_err().to_string();
        assert!(error.contains("inside the asset root"), "{error}");
    }
}

/// A codec with no acceptable encoder for a shape stays a named error rather
/// than writing something else.
#[test]
fn settings_a_codec_cannot_hold_fail_by_name() {
    let with = |codec, channels, sample_rate| AudioConversionSettings {
        codec,
        channels,
        sample_rate,
        ..AudioConversionSettings::default()
    };
    for (settings, source_rate, source_channels, expected) in [
        // Declared by the profile.
        (
            with(AudioCodec::Vorbis, None, None),
            48_000,
            2,
            "vorbis has no encoder",
        ),
        (with(AudioCodec::Opus, Some(3), None), 48_000, 2, "opus"),
        (with(AudioCodec::Flac, Some(9), None), 48_000, 2, "Flac"),
        (with(AudioCodec::Qoa, Some(9), None), 48_000, 2, "Qoa"),
        (with(AudioCodec::Mp3, None, Some(96_000)), 48_000, 2, "mp3"),
        (with(AudioCodec::Qoa, None, Some(1 << 24)), 48_000, 2, "qoa"),
        // Only wrong once the source's channels and rate fill in what is absent.
        (with(AudioCodec::Opus, None, None), 48_000, 3, "opus"),
        (with(AudioCodec::Mp3, None, None), 96_000, 2, "mp3"),
        (with(AudioCodec::Mp3, None, None), 48_000, 3, "mp3"),
    ] {
        let document = profile(settings);
        let project = Project::new(
            "clip.wav",
            &tone_wav(source_rate, source_channels),
            &document,
        );
        let error = import_error(&project);
        assert!(error.contains(expected), "{settings:?}: {error}");
    }
}

#[test]
fn an_ambisonic_clip_converted_to_another_layout_is_refused() {
    let project = Project::new(
        "room_ambix.wav",
        &tone_wav(48_000, 4),
        &profile(AudioConversionSettings {
            codec: AudioCodec::Wav,
            channels: Some(2),
            ..AudioConversionSettings::default()
        }),
    );
    assert!(import_error(&project).contains("ambisonic audio requires four channels"));
}

#[test]
fn a_document_of_another_type_is_not_a_profile() {
    let project = Project::without_profile("clip.wav", &tone_wav(48_000, 1));
    project.write_profile_text("type = \"acacia.audio.audiostategroup\"\nname = \"voice\"\n");
    let error = import_error(&project);
    assert!(error.contains("not a conversion profile"), "{error}");
}

#[test]
fn conversion_profiles_have_their_runtime() {
    AudioConversionProfile::require_runtime_support().unwrap();
}
