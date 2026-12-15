#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>Integer coordinate identifying a tile in the navigation XZ plane.</summary>
public readonly struct TileCoord : IEquatable<TileCoord>
{
    public int X { get; }
    public int Z { get; }

    public TileCoord(int x, int z)
    {
        X = x;
        Z = z;
    }

    public static TileCoord FromWorld(float x, float z, float tileSize)
    {
        NavigationGuards.RequireFinite(x, nameof(x));
        NavigationGuards.RequireFinite(z, nameof(z));
        NavigationGuards.RequirePositive(tileSize, nameof(tileSize));
        return new TileCoord((int)MathF.Floor(x / tileSize), (int)MathF.Floor(z / tileSize));
    }

    public Vector3 WorldOrigin(float tileSize)
    {
        NavigationGuards.RequirePositive(tileSize, nameof(tileSize));
        return new Vector3(X * tileSize, 0f, Z * tileSize);
    }

    public bool Equals(TileCoord other) => X == other.X && Z == other.Z;

    public override bool Equals(object? obj) => obj is TileCoord other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(X, Z);

    public override string ToString() => $"({X}, {Z})";

    public static bool operator ==(TileCoord left, TileCoord right) => left.Equals(right);

    public static bool operator !=(TileCoord left, TileCoord right) => !left.Equals(right);
}
