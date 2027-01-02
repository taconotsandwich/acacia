#nullable enable

namespace Acacia.Engine.Compute;

/// <summary>Why a <see cref="ComputeBuffer"/> call failed.</summary>
public enum ComputeBufferError : byte
{
    /// <summary>The world lacks the registry compute buffers live in.</summary>
    MissingResource = 0,

    /// <summary>The count or stride is not positive, or the buffer is too large.</summary>
    InvalidSize = 1,

    /// <summary>The compute buffer is gone.</summary>
    InvalidBufferHandle = 2,

    /// <summary>The data is not as long as the buffer.</summary>
    DataLengthMismatch = 3,
}
