#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Why a GPU readback or a screen capture failed.</summary>
public enum ReadbackError : byte
{
    /// <summary>The world has no readback to ask, as it has none without a GPU.</summary>
    ReadbackUnavailable = 0,

    /// <summary>The buffer or texture to read was destroyed.</summary>
    SourceDestroyed = 1,

    /// <summary>The texture is multisampled, which the GPU cannot copy to a buffer.</summary>
    MultisampledTexture = 2,

    /// <summary>The texture has a format that is not read back.</summary>
    UnsupportedFormat = 3,

    /// <summary>The texture has a size that is not read back.</summary>
    UnsupportedSize = 4,

    /// <summary>The frames of the screen cannot be copied.</summary>
    ScreenNotCopyable = 5,

    /// <summary>The GPU failed to copy or to map the data.</summary>
    GpuFailure = 6,

    /// <summary>The worker that waits for the GPU is gone.</summary>
    WorkerUnavailable = 7,

    /// <summary>The data is not there yet.</summary>
    NotReady = 8,

    /// <summary>The request was released.</summary>
    AlreadyReleased = 9,

    /// <summary>The captured frame did not become a texture.</summary>
    TextureNotCreated = 10,
}
