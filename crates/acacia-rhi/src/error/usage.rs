use thiserror::Error;

use crate::{BufferUsages, TextureFormat, TextureUsages};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum UsageMismatchError {
    #[error("{operation} buffer lacks required usage {required:?} (actual {actual:?})")]
    MissingBufferUsage {
        operation: &'static str,
        required: BufferUsages,
        actual: BufferUsages,
    },
    #[error("{operation} texture lacks required usage {required:?} (actual {actual:?})")]
    MissingTextureUsage {
        operation: &'static str,
        required: TextureUsages,
        actual: TextureUsages,
    },
    #[error("bound buffer lacks required usage {required:?} (actual {actual:?})")]
    BoundBufferMissingUsage {
        required: BufferUsages,
        actual: BufferUsages,
    },
    #[error("bound texture lacks required usage {required:?} (actual {actual:?})")]
    BoundTextureMissingUsage {
        required: TextureUsages,
        actual: TextureUsages,
    },
    #[error("{attachment} texture lacks RENDER_ATTACHMENT usage (actual {actual:?})")]
    AttachmentMissingRenderUsage {
        attachment: &'static str,
        actual: TextureUsages,
    },
    #[error("transient depth/stencil attachments cannot leave an aspect read-only")]
    TransientDepthStencilReadOnlyAspect,
    #[error("a transient attachment cannot be a resolve target")]
    TransientResolveTarget,
    #[error("transient {attachment} requires clear-load and discard-store operations")]
    TransientAttachmentInvalidOps { attachment: &'static str },
    #[error("texture format {format:?} does not support requested usage {requested:?} (allowed {allowed:?})")]
    FormatUnsupportedUsage {
        format: TextureFormat,
        requested: TextureUsages,
        allowed: TextureUsages,
    },
    #[error("readback buffer lacks required usage {required:?} (actual {actual:?})")]
    ReadbackBufferMissingUsage {
        required: BufferUsages,
        actual: BufferUsages,
    },
    #[error("private buffer readback requires COPY_SRC usage (actual {actual:?})")]
    PrivateReadbackBufferMissingCopySrc { actual: BufferUsages },
    #[error("texture view format {format:?} has no view-capable usage ({texture_usage:?}, allowed {allowed:?})")]
    TextureViewNoSupportedUsage {
        format: TextureFormat,
        texture_usage: TextureUsages,
        allowed: TextureUsages,
    },
    #[error("texture views require sampling, storage, or render-attachment usage")]
    TextureViewRequiresViewableUsage,
}
