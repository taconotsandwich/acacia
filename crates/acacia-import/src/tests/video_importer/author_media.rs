use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_video::{
    BackendId, BackendRegistry, DecodeBackend, DecodeOptions, DecodeRequest, Unsupported,
    VideoAudioCodec, VideoCodec, VideoContainer, VideoDecoder, VideoError, VideoSource,
};

use super::*;

const AUTHOR_FIXTURE_DIRECTORY: &str = "../acacia-video/src/decode/fixtures";
const AUTHOR_MANIFEST: &str = "../acacia-video/src/decode/fixtures/manifest.json";

#[test]
fn animated_gif_is_owned_by_the_video_importer_in_the_production_catalog() {
    let catalog = acacia_asset::ImporterCatalog::new(vec![
        acacia_asset::ImporterCatalogEntry::from_importer(
            &crate::image_importer::ImageImporter::default(),
            acacia_asset::ImporterImplementation::BuiltIn,
            "test-engine",
        )
        .expect("declare image importer"),
        acacia_asset::ImporterCatalogEntry::from_importer(
            &VideoImporter,
            acacia_asset::ImporterImplementation::BuiltIn,
            "test-engine",
        )
        .expect("declare video importer"),
    ])
    .expect("image and video importers have distinct extension ownership");

    let binding = catalog
        .default_binding_for_source(Path::new("animation.gif"))
        .expect("animated GIF has a catalog owner");
    assert_eq!(binding.importer_id(), VideoImporter.metadata().id);
}

#[test]
fn each_author_source_lands_as_canonical_video_or_names_its_unavailable_decoder() {
    let mut transcoded = Vec::new();
    let mut declined = Vec::new();

    for (file, soundtrack) in [
        ("author/h264_aac.mp4", true),
        ("author/vp9_opus.webm", true),
        ("author/hevc.mp4", false),
        ("author/animated.gif", false),
        ("author/ten_bit_av1.webm", false),
        ("author/webm_content.mp4", true),
    ] {
        let fixture = author_fixture(file);
        let source = acacia_video_ffmpeg::inspect_path(&fixture)
            .unwrap_or_else(|error| panic!("inspect source {file}: {error}"));
        let imported = match import_without_engine_backend(&fixture) {
            Ok(imported) => imported,
            Err(error) => {
                let codec = missing_decoder_codec(&error, &source)
                    .unwrap_or_else(|| panic!("import {file}: {error}"));
                declined.push(format!("{file} ({codec})"));
                continue;
            }
        };
        let media = imported.media_path();
        let inspection = acacia_video_ffmpeg::inspect_path(&media)
            .unwrap_or_else(|error| panic!("inspect artifact from {file}: {error}"));
        let profile = acacia_video_ffmpeg::inspect_video_profile_path(&media)
            .unwrap_or_else(|error| panic!("inspect artifact profile from {file}: {error}"));

        assert_eq!(inspection.codec, VideoCodec::Av1, "{file}");
        assert_eq!(inspection.container, VideoContainer::WebM, "{file}");
        assert!(profile.is_canonical(), "{file}");
        assert_eq!(profile.pixel_format(), "yuv420p", "{file}");
        match (soundtrack, inspection.audio) {
            (true, Some(audio)) => assert_eq!(audio.codec, VideoAudioCodec::Opus, "{file}"),
            (false, None) => {}
            (true, None) => panic!("{file} lost its soundtrack"),
            (false, Some(audio)) => panic!("{file} acquired {} audio", audio.codec),
        }
        imported.assert_no_engine_backend_was_reached(file);
        transcoded.push(file);
    }

    let transcoded = if transcoded.is_empty() {
        "none".to_owned()
    } else {
        transcoded.join(", ")
    };
    let declined = if declined.is_empty() {
        "none".to_owned()
    } else {
        declined.join(", ")
    };
    eprintln!(
        "author-media importer outcomes -- transcoded: {transcoded}; declined because this FFmpeg build has no decoder: {declined}"
    );
}

fn missing_decoder_codec(
    error: &AssetRegistryError,
    inspection: &acacia_video_ffmpeg::SourceInspection,
) -> Option<String> {
    let AssetRegistryError::Import(message) = error else {
        return None;
    };
    if !message.contains("unsupported video format:") {
        return None;
    }

    std::iter::once(inspection.codec.to_string())
        .chain(inspection.audio.iter().map(|audio| audio.codec.to_string()))
        .find(|codec| {
            message.contains(&format!(
                "no decoder for {codec} is available in this FFmpeg build"
            ))
        })
}

#[test]
fn audio_only_webm_is_refused_with_its_container_and_codec_named() {
    let fixture = author_fixture("author/audio_only.webm");
    let cache = make_temp_dir("author-audio-only-cache");
    let request = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        fixture.to_string_lossy().into_owned(),
        cache.to_string_lossy().into_owned(),
        unauthored(),
    );
    let (artifact, temporary) = artifact_paths(&request);
    let tripwire = Arc::new(EngineBackendTripwire::default());
    let registry = tripwire_registry(&tripwire);
    let registry_requests = AtomicUsize::new(0);

    let error = VideoImporter
        .execute_with_registry(&request, &mut (), || {
            registry_requests.fetch_add(1, Ordering::Relaxed);
            Ok(&registry)
        })
        .expect_err("audio without video is not a video import")
        .to_string()
        .to_ascii_lowercase();

    assert!(
        error.contains("webm"),
        "the refusal names the container: {error}"
    );
    assert!(
        error.contains("opus"),
        "the refusal names the codec: {error}"
    );
    assert!(
        !artifact.exists(),
        "a rejected source published an artifact"
    );
    assert!(!temporary.exists(), "a rejected source left partial bytes");
    assert_eq!(registry_requests.load(Ordering::Relaxed), 0);
    assert_eq!(tripwire.opens.load(Ordering::Relaxed), 0);
    fs::remove_dir_all(cache).ok();
}

#[test]
fn preserving_ten_bit_av1_is_refused_with_the_codec_and_pixel_format_named() {
    let fixture = author_fixture("author/ten_bit_av1.webm");
    let cache = make_temp_dir("author-ten-bit-cache");
    let settings = authored(&VideoImportSettings {
        mode: VideoImportMode::Preserve,
        ..VideoImportSettings::default()
    });
    let request = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        fixture.to_string_lossy().into_owned(),
        cache.to_string_lossy().into_owned(),
        settings,
    );
    let (artifact, temporary) = artifact_paths(&request);
    let tripwire = Arc::new(EngineBackendTripwire::default());
    let registry = tripwire_registry(&tripwire);
    let registry_requests = AtomicUsize::new(0);

    let error = VideoImporter
        .execute_with_registry(&request, &mut (), || {
            registry_requests.fetch_add(1, Ordering::Relaxed);
            Ok(&registry)
        })
        .expect_err("the runtime profile is eight-bit only")
        .to_string()
        .to_ascii_lowercase();

    assert!(
        error.contains("av1"),
        "the refusal names the codec: {error}"
    );
    assert!(
        error.contains("yuv420p10le") && error.contains("8-bit 4:2:0"),
        "the refusal names the incompatible profile: {error}"
    );
    assert!(
        !artifact.exists(),
        "a rejected source published an artifact"
    );
    assert!(!temporary.exists(), "a rejected source left partial bytes");
    assert_eq!(registry_requests.load(Ordering::Relaxed), 0);
    assert_eq!(tripwire.opens.load(Ordering::Relaxed), 0);
    fs::remove_dir_all(cache).ok();
}

#[test]
fn an_mp4_suffix_with_webm_content_is_judged_by_the_content() {
    let fixture = author_fixture("author/webm_content.mp4");
    assert_eq!(
        fixture.extension().and_then(|value| value.to_str()),
        Some("mp4")
    );
    let source = acacia_video_ffmpeg::inspect_path(&fixture).expect("inspect lying extension");
    assert_eq!(source.container, VideoContainer::WebM);
    assert_eq!(source.codec, VideoCodec::Vp9);

    let imported = import_without_engine_backend(&fixture).expect("import WebM content");
    let media = imported.media_path();
    let artifact = acacia_video_ffmpeg::inspect_path(&media)
        .expect("inspect artifact produced from lying extension");
    let profile = acacia_video_ffmpeg::inspect_video_profile_path(&media)
        .expect("inspect artifact profile produced from lying extension");
    assert_eq!(artifact.container, VideoContainer::WebM);
    assert_eq!(artifact.codec, VideoCodec::Av1);
    assert!(profile.is_canonical());
    assert_eq!(profile.pixel_format(), "yuv420p");
    imported.assert_no_engine_backend_was_reached("author/webm_content.mp4");

    let cache = make_temp_dir("author-lying-extension-cache");
    let settings = authored(&VideoImportSettings {
        mode: VideoImportMode::Preserve,
        ..VideoImportSettings::default()
    });
    let request = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        fixture.to_string_lossy().into_owned(),
        cache.to_string_lossy().into_owned(),
        settings,
    );
    let (artifact, temporary) = artifact_paths(&request);
    let tripwire = Arc::new(EngineBackendTripwire::default());
    let registry = tripwire_registry(&tripwire);
    let error = VideoImporter
        .execute_with_registry(&request, &mut (), || Ok(&registry))
        .expect_err("preserving VP9 WebM must be refused")
        .to_string()
        .to_ascii_lowercase();

    assert!(error.contains("vp9"), "content codec is named: {error}");
    assert!(
        error.contains("webm"),
        "content container is named: {error}"
    );
    assert!(
        !error.contains("mp4"),
        "the lying extension affected the decision: {error}"
    );
    assert!(!artifact.exists(), "the rejected preserve published bytes");
    assert!(
        !temporary.exists(),
        "the rejected preserve left partial bytes"
    );
    assert_eq!(tripwire.opens.load(Ordering::Relaxed), 0);
    fs::remove_dir_all(cache).ok();
}

struct ImportedAuthorSource {
    artifact: PathBuf,
    cache: PathBuf,
    registry_requests: usize,
    backend: Arc<EngineBackendTripwire>,
}

impl ImportedAuthorSource {
    /// The canonical media inside the published artifact, as a file to inspect.
    ///
    /// The importer publishes a versioned envelope rather than loose media, so
    /// FFmpeg is pointed at the payload the runtime would hand a decoder rather
    /// than at the four magic bytes in front of it.
    fn media_path(&self) -> PathBuf {
        let artifact = fs::read(&self.artifact).expect("read published artifact");
        let media = acacia_video::parse_canonical_video_artifact(&artifact)
            .expect("the importer publishes a canonical artifact")
            .expect("canonical artifact v1 parses");
        let path = self.artifact.with_extension("media");
        fs::write(&path, media).expect("write canonical media for inspection");
        path
    }

    fn assert_no_engine_backend_was_reached(&self, file: &str) {
        assert_eq!(
            self.registry_requests, 0,
            "{file} was offered to the engine backend registry"
        );
        assert_eq!(
            self.backend.opens.load(Ordering::Relaxed),
            0,
            "{file} opened an engine decode backend"
        );
    }
}

impl Drop for ImportedAuthorSource {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.cache).ok();
    }
}

fn import_without_engine_backend(
    source: &Path,
) -> Result<ImportedAuthorSource, AssetRegistryError> {
    let cache = make_temp_dir("author-media-cache");
    let request = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().into_owned(),
        cache.to_string_lossy().into_owned(),
        unauthored(),
    );
    let (artifact, temporary) = artifact_paths(&request);
    let backend = Arc::new(EngineBackendTripwire::default());
    let registry = tripwire_registry(&backend);
    let registry_requests = AtomicUsize::new(0);

    let result = VideoImporter.execute_with_registry(&request, &mut (), || {
        registry_requests.fetch_add(1, Ordering::Relaxed);
        Ok(&registry)
    });
    let registry_requests = registry_requests.load(Ordering::Relaxed);
    if let Err(error) = result {
        assert!(
            !artifact.exists(),
            "a declined import published an artifact"
        );
        assert!(
            !temporary.exists(),
            "a declined import left partial artifact bytes"
        );
        assert_eq!(
            registry_requests, 0,
            "a declined author source reached the engine backend registry"
        );
        assert_eq!(
            backend.opens.load(Ordering::Relaxed),
            0,
            "a declined author source opened an engine decode backend"
        );
        fs::remove_dir_all(cache).ok();
        return Err(error);
    }

    Ok(ImportedAuthorSource {
        artifact,
        cache,
        registry_requests,
        backend,
    })
}

fn tripwire_registry(backend: &Arc<EngineBackendTripwire>) -> BackendRegistry {
    let backend: Arc<dyn DecodeBackend> = Arc::clone(backend) as Arc<dyn DecodeBackend>;
    BackendRegistry::new(vec![backend]).expect("tripwire is one terminal backend")
}

#[derive(Default)]
struct EngineBackendTripwire {
    opens: AtomicUsize,
}

impl DecodeBackend for EngineBackendTripwire {
    fn id(&self) -> BackendId {
        BackendId::Av1Software
    }

    fn probe(&self, _request: &DecodeRequest) -> Result<(), Unsupported> {
        Err(Unsupported::Disabled)
    }

    fn open(
        &self,
        _source: Arc<dyn VideoSource>,
        _options: DecodeOptions,
    ) -> Result<Box<dyn VideoDecoder>, VideoError> {
        self.opens.fetch_add(1, Ordering::Relaxed);
        Err(VideoError::Unsupported(
            "author media reached an engine decode backend".into(),
        ))
    }

    fn is_terminal(&self) -> bool {
        true
    }
}

fn author_fixture(file: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = root.join(AUTHOR_FIXTURE_DIRECTORY).join(file);
    if path.is_file() {
        return path;
    }

    let manifest = fs::read_to_string(root.join(AUTHOR_MANIFEST))
        .expect("read fixture manifest for missing author evidence");
    let reason = absent_reason(&manifest, file)
        .unwrap_or_else(|| "the checked-in manifest does not account for it".to_owned());
    panic!("author fixture {file} was not run: {reason}");
}

fn absent_reason(manifest: &str, wanted: &str) -> Option<String> {
    let mut inside = false;
    let mut file = None;
    let mut reason = None;
    for line in manifest.lines() {
        if line == "  \"absent_fixtures\": [" {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        if line == "  ]" {
            break;
        }
        if let Some(value) = manifest_string(line, "      \"file\": ") {
            file = Some(value);
        } else if let Some(value) = manifest_string(line, "      \"reason\": ") {
            reason = Some(value);
        } else if matches!(line, "    }," | "    }") {
            if file.as_deref() == Some(wanted) {
                return reason;
            }
            file = None;
            reason = None;
        }
    }
    None
}

fn manifest_string(line: &str, prefix: &str) -> Option<String> {
    let value = line.strip_prefix(prefix)?;
    let value = value.strip_suffix(',').unwrap_or(value);
    Some(value.strip_prefix('"')?.strip_suffix('"')?.to_owned())
}
