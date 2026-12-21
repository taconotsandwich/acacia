#nullable enable
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Rendering;

/// <summary>A set of <see cref="RenderingPath"/> values supported by a render feature.</summary>
public readonly struct RenderingPaths : IEquatable<RenderingPaths>
{
    private readonly byte _bits;

    private RenderingPaths(byte bits)
    {
        _bits = bits;
    }

    internal byte Bits => _bits;

    public static RenderingPaths None => default;

    public static RenderingPaths All => new(0b111);

    public static RenderingPaths Only(RenderingPath path)
    {
        EnumGuards.ThrowIfUndefined(path, nameof(path));
        return new((byte)(1 << (int)path));
    }

    public RenderingPaths With(RenderingPath path)
    {
        EnumGuards.ThrowIfUndefined(path, nameof(path));
        return new((byte)(_bits | (1 << (int)path)));
    }

    public bool Contains(RenderingPath path)
    {
        EnumGuards.ThrowIfUndefined(path, nameof(path));
        return (_bits & (1 << (int)path)) != 0;
    }

    public bool Equals(RenderingPaths other) => _bits == other._bits;

    public override bool Equals(object? obj) => obj is RenderingPaths other && Equals(other);

    public override int GetHashCode() => _bits.GetHashCode();

    public override string ToString() => $"RenderingPaths(0x{_bits:X})";

    public static bool operator ==(RenderingPaths left, RenderingPaths right) => left.Equals(right);

    public static bool operator !=(RenderingPaths left, RenderingPaths right) => !left.Equals(right);
}
