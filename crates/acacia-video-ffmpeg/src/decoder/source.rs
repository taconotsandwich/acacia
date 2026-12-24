//! Giving a container a path, because FFmpeg's safe API takes nothing else.
//!
//! `ff::format::input` opens a filename. A [`VideoSource`] may be a range of a
//! packed archive or a byte slice with no name at all, so one that has no path
//! of its own is spooled to a temporary file for as long as a handle to it
//! lives. A source that *is* a file is opened where it lies and nothing is
//! copied. The whole arrangement exists only until the streaming demuxer
//! replaces it.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use ffmpeg_next as ff;

use acacia_video::{VideoError, VideoSource};

static FFMPEG_INIT: OnceLock<Result<(), String>> = OnceLock::new();

/// A path FFmpeg can open, for a source that may not have one.
///
/// Shared by one loaded clip and all of its decoders: every surface opens the
/// same path, and the last owner removes the spooled file if there was one.
#[derive(Debug)]
pub(crate) struct FfmpegSource {
    /// Held so the bytes the spooled copy came from outlive this handle, and
    /// so a clip's source is not dropped while a decoder still reads it.
    _source: Arc<dyn VideoSource>,
    path: PathBuf,
    spooled: bool,
}

impl FfmpegSource {
    /// Give `source` a path, copying it to a temporary file only when it has
    /// none of its own.
    pub(crate) fn new(source: Arc<dyn VideoSource>) -> Result<Arc<Self>, VideoError> {
        init_ffmpeg()?;
        if source.size() == 0 {
            return Err(VideoError::Empty);
        }
        if let Some(path) = source.path() {
            let path = path.to_path_buf();
            return Ok(Arc::new(Self {
                _source: source,
                path,
                spooled: false,
            }));
        }
        let path = std::env::temp_dir().join(format!("acacia-video-{}.container", uuid::Uuid::new_v4()));
        std::fs::write(&path, read_to_end(source.as_ref())?)
            .map_err(|e| VideoError::Decode(format!("temporary video write: {e}")))?;
        Ok(Arc::new(Self {
            _source: source,
            path,
            spooled: true,
        }))
    }

    /// The path itself, without the trait's "if there is one" wrapper.
    ///
    /// Distinct from `VideoSource::path` on the same type, which has to answer
    /// `Option`. This one always has an answer, which is the whole point of
    /// the type.
    pub(crate) fn file_path(&self) -> &std::path::Path {
        &self.path
    }
}

/// A source in its own right, so a clip can hold the path-bearing form and
/// hand it to the registry like any other source.
///
/// Without this the registry's backend-neutral `Arc<dyn VideoSource>` would
/// force a fresh spool per surface: the backend would see a source with no
/// path and copy the whole container again. Wrapping one of these is free --
/// `FfmpegSource::new` finds the path and opens it where it lies.
impl VideoSource for FfmpegSource {
    fn size(&self) -> u64 {
        self._source.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, VideoError> {
        self._source.read_at(offset, buf)
    }

    fn path(&self) -> Option<&std::path::Path> {
        Some(&self.path)
    }
}

impl Drop for FfmpegSource {
    fn drop(&mut self) {
        if self.spooled {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Read a whole source into memory, refusing to abort the process if it does
/// not fit. Only the spooling path needs this, and only until it goes away.
fn read_to_end(source: &dyn VideoSource) -> Result<Vec<u8>, VideoError> {
    let size = usize::try_from(source.size())
        .map_err(|_| VideoError::Unsupported("video source is larger than memory".into()))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| VideoError::Decode(format!("reserve {size} bytes for video source")))?;
    bytes.resize(size, 0);
    let mut filled = 0;
    while filled < size {
        let count = source.read_at(filled as u64, &mut bytes[filled..])?;
        if count == 0 {
            break;
        }
        filled += count;
    }
    bytes.truncate(filled);
    Ok(bytes)
}

/// Ready FFmpeg for use, once per process. Every path that opens a decoder, an
/// encoder or a probe comes through here first, so none of them runs against
/// an FFmpeg the bindings do not describe.
pub fn init_ffmpeg() -> Result<(), VideoError> {
    FFMPEG_INIT
        .get_or_init(|| {
            for (library, loaded, bound) in [
                ("libavutil", ff::util::version(), ff::ffi::LIBAVUTIL_VERSION_MAJOR),
                ("libavcodec", ff::codec::version(), ff::ffi::LIBAVCODEC_VERSION_MAJOR),
                ("libavformat", ff::format::version(), ff::ffi::LIBAVFORMAT_VERSION_MAJOR),
                (
                    "libswresample",
                    ff::software::resampling::version(),
                    ff::ffi::LIBSWRESAMPLE_VERSION_MAJOR,
                ),
                (
                    "libswscale",
                    ff::software::scaling::version(),
                    ff::ffi::LIBSWSCALE_VERSION_MAJOR,
                ),
            ] {
                require_bound_major(library, loaded, bound)?;
            }
            ff::init().map_err(|error| format!("ffmpeg init: {error}"))?;
            ff::util::log::set_level(ff::util::log::Level::Error);
            Ok(())
        })
        .clone()
        .map_err(VideoError::Decode)
}

/// Refuse a loaded `library` whose major version is not the one the bindings
/// were generated from. The bindings read FFmpeg's structures at fixed
/// offsets, and a major version moves those: a stream's width would be read
/// out of some other field. `loaded` is the packed version the library
/// reports, its major above the low sixteen bits.
pub(super) fn require_bound_major(library: &str, loaded: u32, bound: i32) -> Result<(), String> {
    let loaded = loaded >> 16;
    if u32::try_from(bound) == Ok(loaded) {
        return Ok(());
    }
    Err(format!(
        "this program loaded {library} {loaded}, but its FFmpeg bindings are for {library} {bound}"
    ))
}
