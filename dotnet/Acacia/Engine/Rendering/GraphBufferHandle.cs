#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Typed handle to a buffer declared or imported in a <see cref="RenderGraph"/>.
/// Handles are scoped to the graph instance that produced them.
/// </summary>
public readonly struct GraphBufferHandle : IEquatable<GraphBufferHandle>
{
    internal readonly ulong Raw;

    internal GraphBufferHandle(ulong raw)
    {
        Raw = raw;
    }

    /// <summary>Sentinel invalid buffer handle.</summary>
    public static GraphBufferHandle Invalid => default;

    /// <summary>Whether this handle references a non-null graph resource slot.</summary>
    public bool IsValid => (uint)(Raw >> 32) != 0;

    public bool Equals(GraphBufferHandle other) => Raw == other.Raw;

    public override bool Equals(object? obj) => obj is GraphBufferHandle other && Equals(other);

    public override int GetHashCode() => Raw.GetHashCode();

    public override string ToString() => IsValid ? $"GraphBufferHandle(0x{Raw:X16})" : "GraphBufferHandle.Invalid";

    public static bool operator ==(GraphBufferHandle left, GraphBufferHandle right) => left.Equals(right);

    public static bool operator !=(GraphBufferHandle left, GraphBufferHandle right) => !left.Equals(right);
}
