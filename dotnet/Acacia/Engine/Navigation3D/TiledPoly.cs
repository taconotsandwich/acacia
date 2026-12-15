#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// A polygon located inside a specific tile of a <see cref="TiledNavMesh"/>.
/// Mirrors Rust's <c>TiledPoly</c>.
/// </summary>
public readonly struct TiledPoly : IEquatable<TiledPoly>
{
    public TileCoord Tile { get; }
    public uint Poly { get; }

    public TiledPoly(TileCoord tile, uint poly)
    {
        Tile = tile;
        Poly = poly;
    }

    public bool Equals(TiledPoly other) => Tile.Equals(other.Tile) && Poly == other.Poly;

    public override bool Equals(object? obj) => obj is TiledPoly other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Tile, Poly);

    public override string ToString() => $"{Tile}#{Poly}";

    public static bool operator ==(TiledPoly left, TiledPoly right) => left.Equals(right);

    public static bool operator !=(TiledPoly left, TiledPoly right) => !left.Equals(right);
}
