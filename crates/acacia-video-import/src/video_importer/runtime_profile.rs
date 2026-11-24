use std::path::Path;
use std::time::Instant;

use acacia_asset::ImportProgressSink;
use acacia_video::{DecodeBackend, DecodeOptions, DecodeRequest, FileSource, VideoError};

pub(super) fn validate(
    path: &Path,
    full: bool,
    deadline: Option<Instant>,
    progress: &dyn ImportProgressSink,
) -> Result<(), VideoError> {
    let check = || {
        if progress.is_cancelled() || deadline.is_some_and(|limit| Instant::now() >= limit) {
            Err(VideoError::Interrupted)
        } else {
            Ok(())
        }
    };
    check()?;
    // This is the same terminal backend used to load runtime clips. No
    // hardware availability or registry override changes artifact acceptance.
    let backend = acacia_video::decode::av1::Av1Backend;
    let mut decoder = backend.open(FileSource::open(path)?, DecodeOptions::default())?;
    // Video-only backends deliberately accept pictures with surround tracks.
    // Publication also promises a playable soundtrack; the import regression
    // starts the real streaming voice for every accepted layout.
    if let Some(audio) = decoder.audio_metadata()
        && !matches!(audio.channels, 1 | 2)
    {
        return Err(VideoError::Unsupported(format!(
            "Opus with {} channels needs the multistream decoder",
            audio.channels
        )));
    }
    let (width, height) = decoder.dimensions();
    let request = DecodeRequest::new(decoder.codec(), decoder.container(), width, height)
        .with_audio(decoder.audio_metadata().map(|audio| audio.codec));
    backend
        .probe(&request)
        .map_err(|error| VideoError::Unsupported(error.to_string()))?;
    check()?;
    if decoder.next_frame()?.is_none() {
        return Err(VideoError::Empty);
    }
    if full {
        loop {
            check()?;
            if decoder.next_frame()?.is_none() {
                break;
            }
        }
    }
    check()
}
