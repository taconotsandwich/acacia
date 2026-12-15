#nullable enable
using System.Numerics;
using System.Runtime.CompilerServices;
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

/// <summary>
/// Decoded ATIL navmesh tile ready to be loaded into a <see cref="TiledNavMesh"/>.
/// Mirrors Rust's <c>NavMeshTile</c>. Dispose to release the native handle.
/// </summary>
public sealed class NavMeshTile : IDisposable
{
    private ulong _handle;
    private bool _disposed;

    /// <summary>Tile coordinate decoded from the tile envelope.</summary>
    public TileCoord Coord { get; }

    /// <summary>Number of polygons in this tile's mesh.</summary>
    public uint PolygonCount { get; }

    internal NavMeshTile(ulong handle, TileCoord coord, uint polygonCount)
    {
        _handle = handle;
        Coord = coord;
        PolygonCount = polygonCount;
    }

    /// <summary>Decode an ATIL-encoded tile blob into a <see cref="NavMeshTile"/>.</summary>
    public static NavMeshTile FromBytes(ReadOnlySpan<byte> bytes)
    {
        if (bytes.IsEmpty)
            throw new ArgumentException("Tile bytes must not be empty.", nameof(bytes));

        int x = 0;
        int z = 0;
        uint polygonCount = 0;
        ulong handle;
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                handle = NativeMethods.acacia_nav3d_tile_from_bytes(
                    (IntPtr)ptr,
                    (uint)bytes.Length,
                    (IntPtr)(&x),
                    (IntPtr)(&z),
                    (IntPtr)(&polygonCount));
            }
        }
        if (handle == 0)
            throw new ArgumentException(
                NativeErrors.Describe("Failed to decode tile blob"),
                nameof(bytes));

        return new NavMeshTile(handle, new TileCoord(x, z), polygonCount);
    }

    internal ulong Handle
    {
        get
        {
            ThrowIfDisposed();
            return _handle;
        }
    }

    public void Dispose()
    {
        if (_disposed)
            return;
        _disposed = true;
        if (_handle != 0)
        {
            NativeMethods.acacia_nav3d_tile_destroy(_handle);
            _handle = 0;
        }
        GC.SuppressFinalize(this);
    }

    ~NavMeshTile()
    {
        if (_handle != 0)
        {
            NativeMethods.acacia_nav3d_tile_destroy(_handle);
            _handle = 0;
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(NavMeshTile));
    }
}
