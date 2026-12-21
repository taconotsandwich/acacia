#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Typed handle to a buffer declared or imported in a <see cref="RenderGraph"/>.
/// Handles are scoped to the graph instance that produced them.
/// </summary>
public readonly struct RenderBufferHandle : IEquatable<RenderBufferHandle>
{
    internal readonly ulong Raw;

    internal RenderBufferHandle(ulong raw)
    {
        Raw = raw;
    }

    /// <summary>Sentinel invalid buffer handle.</summary>
    public static RenderBufferHandle Invalid => default;

    /// <summary>Whether this handle references a non-null graph resource slot.</summary>
    public bool IsValid => (uint)(Raw >> 32) != 0;

    public bool Equals(RenderBufferHandle other) => Raw == other.Raw;

    public override bool Equals(object? obj) => obj is RenderBufferHandle other && Equals(other);

    public override int GetHashCode() => Raw.GetHashCode();

    public override string ToString() => IsValid ? $"RenderBufferHandle(0x{Raw:X16})" : "RenderBufferHandle.Invalid";

    public static bool operator ==(RenderBufferHandle left, RenderBufferHandle right) => left.Equals(right);

    public static bool operator !=(RenderBufferHandle left, RenderBufferHandle right) => !left.Equals(right);
}
