/// Why a readback of a compute buffer, a render texture or the screen failed.
/// The variants cross the C ABI by their position, in the order of C#
/// `ReadbackError`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ReadbackError {
    /// The world lacks a resource readbacks need, as one without a GPU does.
    #[error("the world has no GPU readback")]
    ReadbackUnavailable,

    /// The buffer or texture was destroyed before its copy was made.
    #[error("the buffer or texture to read back is destroyed")]
    SourceDestroyed,

    #[error("a multisampled texture cannot be read back")]
    MultisampledTexture,

    #[error("the texture's format cannot be read back")]
    UnsupportedFormat,

    /// The texture is empty, or holds more bytes than one readback can.
    #[error("a texture of this size cannot be read back")]
    UnsupportedSize,

    /// The frames of the screen cannot be copied on this platform.
    #[error("the screen's frames cannot be copied")]
    ScreenNotCopyable,

    #[error("the GPU copy of the readback failed")]
    GpuFailure,

    /// No thread could start to wait for the copy.
    #[error("no thread could start to wait for the readback")]
    WorkerUnavailable,

    /// The readback is still pending.
    #[error("the readback is not done yet")]
    NotReady,

    /// The request was released, and its data with it.
    #[error("the readback request is released")]
    AlreadyReleased,

    /// The captured pixels could not become a runtime texture.
    #[error("the readback's pixels could not become a runtime texture")]
    TextureNotCreated,
}
