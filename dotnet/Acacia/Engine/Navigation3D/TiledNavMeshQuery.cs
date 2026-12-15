#nullable enable
using System.Numerics;
using System.Runtime.CompilerServices;
using Acacia.Engine.Navigation;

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

/// <summary>
/// Query engine over a <see cref="TiledNavMesh"/> with independent per-query
/// area costs. Mirrors Rust's <c>TiledNavMeshQuery</c>.
/// </summary>
public sealed class TiledNavMeshQuery : IDisposable
{
    private const uint InitialPathCapacity = 64;
    private readonly TiledNavMesh _tiled;
    private ulong _handle;
    private bool _disposed;

    public TiledNavMeshQuery(TiledNavMesh tiled)
    {
        ArgumentNullException.ThrowIfNull(tiled);
        ulong handle = NativeMethods.acacia_nav3d_tiled_query_create(tiled.Handle);
        if (handle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to allocate native TiledNavMeshQuery"));
        _tiled = tiled;
        _handle = handle;
    }

    /// <summary>Underlying tiled navmesh queried by this instance.</summary>
    public TiledNavMesh Tiled => _tiled;

    /// <summary>Override the traversal cost multiplier for <paramref name="area"/>.</summary>
    public void SetAreaCost(byte area, float cost)
    {
        ulong handle = ActiveHandle();
        NavigationGuards.RequireAreaIndex(area, nameof(area));
        NavigationGuards.RequireAreaCost(cost, nameof(cost));
        byte ok = NativeMethods.acacia_nav3d_tiled_query_set_area_cost(handle, area, cost);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(SetAreaCost)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_tiled_query_set_area_cost failed"));
    }

    /// <summary>Current traversal cost multiplier for <paramref name="area"/>.</summary>
    public float AreaCost(byte area)
    {
        ulong handle = ActiveHandle();
        NavigationGuards.RequireAreaIndex(area, nameof(area));
        unsafe
        {
            float cost = 0f;
            byte ok = NativeMethods.acacia_nav3d_tiled_query_get_area_cost(handle, area, (IntPtr)(&cost));
            if (!NavigationGuards.ReadBoolByte(ok, nameof(AreaCost)))
                throw new InvalidOperationException(
                    NativeErrors.Describe("acacia_nav3d_tiled_query_get_area_cost failed"));
            return cost;
        }
    }

    /// <summary>
    /// Find the nearest polygon across all loaded tiles within
    /// <paramref name="extents"/> of <paramref name="position"/>, returning
    /// both the located <see cref="TiledPoly"/> and its projected position,
    /// or <c>null</c> when none is in range.
    /// </summary>
    public (TiledPoly Poly, Vector3 Position)? FindNearestPoly(Vector3 position, Vector3 extents)
    {
        ulong handle = ActiveHandle();
        NavigationGuards.RequireFinite(position, nameof(position));
        NavigationGuards.RequireFinite(extents, nameof(extents));
        var ffiPos = new Vec3 { X = position.X, Y = position.Y, Z = position.Z };
        var ffiExtents = new Vec3 { X = extents.X, Y = extents.Y, Z = extents.Z };
        unsafe
        {
            FfiTileCoord tile = default;
            uint poly = 0;
            Vec3 projected = default;
            byte found = NativeMethods.acacia_nav3d_tiled_query_find_nearest_poly(
                handle,
                ffiPos,
                ffiExtents,
                (IntPtr)(&tile),
                (IntPtr)(&poly),
                (IntPtr)(&projected));
            if (!NavigationGuards.ReadBoolByte(found, nameof(FindNearestPoly)))
                return null;
            return (
                new TiledPoly(new TileCoord(tile.X, tile.Z), poly),
                new Vector3(projected.X, projected.Y, projected.Z));
        }
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/> across the loaded tile set. Returns
    /// <see cref="NavPath3D.Empty"/> when no path exists.
    /// </summary>
    public NavPath3D FindPath(Vector3 start, Vector3 goal)
    {
        TryFindPath(start, goal, out NavPath3D path);
        return path;
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/> across the loaded tile set. Returns
    /// <c>false</c> and writes <see cref="NavPath3D.Empty"/> into
    /// <paramref name="path"/> when no path exists.
    /// </summary>
    public bool TryFindPath(Vector3 start, Vector3 goal, out NavPath3D path)
    {
        ulong handle = ActiveHandle();
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));

        var ffiStart = new Vec3 { X = start.X, Y = start.Y, Z = start.Z };
        var ffiGoal = new Vec3 { X = goal.X, Y = goal.Y, Z = goal.Z };
        uint capacity = InitialPathCapacity;
        unsafe
        {
            while (capacity > 0)
            {
                var buffer = new Vec3[capacity];
                uint count = 0;
                byte isComplete = 0;
                float totalLength = 0f;
                int written;
                fixed (Vec3* ptr = buffer)
                {
                    written = NativeMethods.acacia_nav3d_tiled_query_find_path(
                        handle,
                        ffiStart,
                        ffiGoal,
                        (IntPtr)ptr,
                        capacity,
                        (IntPtr)(&count),
                        (IntPtr)(&isComplete),
                        (IntPtr)(&totalLength));
                }
                if (written == NavigationGuards.TruncatedCode)
                {
                    capacity = NavigationGuards.GrowCapacity(capacity);
                    continue;
                }
                if (written < 0)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"acacia_nav3d_tiled_query_find_path failed (rc={written})"));
                }
                if (count == 0)
                {
                    path = NavPath3D.Empty;
                    return false;
                }

                var waypoints = new Vector3[written];
                for (int i = 0; i < written; i++)
                    waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
                NavigationGuards.RequireNonNegative(totalLength, nameof(TryFindPath));
                path = new NavPath3D(
                    waypoints,
                    NavigationGuards.ReadBoolByte(isComplete, nameof(TryFindPath)),
                    totalLength);
                return true;
            }
        }
        throw new InvalidOperationException("Tiled nav path capacity exceeded uint range.");
    }

    public void Dispose()
    {
        if (_disposed)
            return;
        _disposed = true;
        if (_handle != 0)
        {
            NativeMethods.acacia_nav3d_tiled_query_destroy(_handle);
            _handle = 0;
        }
        GC.SuppressFinalize(this);
    }

    ~TiledNavMeshQuery()
    {
        if (_handle != 0)
        {
            NativeMethods.acacia_nav3d_tiled_query_destroy(_handle);
            _handle = 0;
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private ulong ActiveHandle()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(TiledNavMeshQuery));
        _ = _tiled.Handle;
        return _handle;
    }
}
