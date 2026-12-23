using System.Runtime.InteropServices;

namespace Acacia.Engine.Collections;

/// <summary>
/// A stable, generational handle to an element in a <see cref="BvhTree2D{T}"/> or <see cref="BvhTree3D{T}"/>.
/// Distinct from <see cref="SpatialHandle"/> so the type system prevents cross-container misuse.
/// Layout-compatible with the native <c>FfiBvhHandle</c> struct.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct BvhHandle : IEquatable<BvhHandle>
{
    /// <summary>The slot index in the owning tree.</summary>
    public uint Index { get; }

    /// <summary>The generation counter, bumped whenever the slot is reused.</summary>
    public uint Generation { get; }

    /// <summary>
    /// Construct a handle from its raw parts. Intended for FFI plumbing; do not fabricate handles in user code.
    /// </summary>
    public BvhHandle(uint index, uint generation)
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
