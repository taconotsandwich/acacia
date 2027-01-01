using System.Runtime.InteropServices;

namespace Acacia.Engine.Collections;

/// <summary>
/// A stable handle to an element in a <see cref="BvhTree2D{T}"/> or <see cref="BvhTree3D{T}"/>.
/// It goes stale when its element is removed or the container is cleared, and an unset handle
/// (<c>default</c>) names no element.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct BvhHandle : IEquatable<BvhHandle>
{
    internal uint Index { get; }

    internal uint Generation { get; }

    internal BvhHandle(uint index, uint generation)
    {
        Index = index;
        Generation = generation;
    }

    /// <inheritdoc/>
    public bool Equals(BvhHandle other) => Index == other.Index && Generation == other.Generation;

    /// <inheritdoc/>
    public override bool Equals(object? obj) => obj is BvhHandle other && Equals(other);

    /// <inheritdoc/>
    public override int GetHashCode() => HashCode.Combine(Index, Generation);

    /// <inheritdoc/>
    public override string ToString() => $"BvhHandle(index={Index}, gen={Generation})";

    public static bool operator ==(BvhHandle left, BvhHandle right) => left.Equals(right);

    public static bool operator !=(BvhHandle left, BvhHandle right) => !left.Equals(right);
}
