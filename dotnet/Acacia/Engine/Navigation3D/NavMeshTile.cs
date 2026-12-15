#nullable enable
using System.Runtime.CompilerServices;

namespace Acacia.Engine.Navigation3D;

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
