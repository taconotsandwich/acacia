use std::ops::{Deref, DerefMut};
use std::sync::{Mutex, MutexGuard, PoisonError};

use ffmpeg_next as ff;

static AV1_ENCODER_LIFECYCLE: Mutex<()> = Mutex::new(());

/// An opened FFmpeg video encoder whose lifecycle edges are serialized.
///
/// SVT-AV1 3.1.2's `Source/Lib/Globals/enc_handle.c` keeps the process-global
/// `lp_group` processor table without synchronization. `svt_av1_enc_init_handle`
/// allocates the table before `svt_enc_handle_ctor` calls
/// `init_thread_management_params` to clear and repopulate it, while
/// `svt_av1_enc_deinit_handle` frees the table and sets its pointer back to
/// null. Concurrent FFmpeg encoder opens and closes can therefore race through
/// that shared table. Upstream master removed the table, but packaged versions
/// that still carry it require these edges to remain serialized.
pub struct SerializedVideoEncoder {
    encoder: Option<ff::encoder::Video>,
}

impl SerializedVideoEncoder {
    /// Open an encoder while excluding another wrapped encoder's open or drop.
    pub fn open(
        context: ff::codec::encoder::video::Video,
        codec: ff::Codec,
        options: Option<ff::Dictionary<'_>>,
    ) -> Result<Self, ff::Error> {
        let _guard = lifecycle_guard();
        let encoder = match options {
            Some(options) => context.open_as_with(codec, options)?,
            None => context.open_as(codec)?,
        };
        Ok(Self {
            encoder: Some(encoder),
        })
    }

    fn encoder(&self) -> &ff::encoder::Video {
        self.encoder
            .as_ref()
            .expect("the encoder is present until its wrapper is dropped")
    }

    fn encoder_mut(&mut self) -> &mut ff::encoder::Video {
        self.encoder
            .as_mut()
            .expect("the encoder is present until its wrapper is dropped")
    }
}

impl Deref for SerializedVideoEncoder {
    type Target = ff::encoder::Video;

    fn deref(&self) -> &Self::Target {
        self.encoder()
    }
}

impl DerefMut for SerializedVideoEncoder {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.encoder_mut()
    }
}

impl AsRef<ff::codec::Context> for SerializedVideoEncoder {
    fn as_ref(&self) -> &ff::codec::Context {
        self.encoder().as_ref()
    }
}

impl Drop for SerializedVideoEncoder {
    fn drop(&mut self) {
        let _guard = lifecycle_guard();
        drop(self.encoder.take());
    }
}

fn lifecycle_guard() -> MutexGuard<'static, ()> {
    AV1_ENCODER_LIFECYCLE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "../tests/encoder_lifecycle/mod.rs"]
mod tests;
