#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Type of compute buffer, controlling GPU usage flags.
/// </summary>
public enum ComputeBufferType
{
    /// <summary>Read/write structured storage buffer.</summary>
    Default = 0,

    /// <summary>Buffer for indirect dispatch/draw arguments.</summary>
    IndirectArguments = 1,

    /// <summary>Byte-addressable raw buffer.</summary>
    Raw = 2,
}
