#nullable enable
using System.Numerics;
using System.Runtime.CompilerServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Handle-owning wrapper over a tiled navmesh container. Mirrors Rust's
/// <c>TiledNavMesh</c>: load/unload decoded <see cref="NavMeshTile"/> values,
/// configure streaming policies and sources, and run path queries via
/// <see cref="TiledNavMeshQuery"/>.
/// </summary>
public sealed class TiledNavMesh : IDisposable
{
    private ulong _handle;
    private bool _disposed;

    /// <summary>
    /// Create a tiled navmesh that holds tiles of size
    /// <paramref name="tileSize"/> world units for <paramref name="agentTypeId"/>.
    /// </summary>
    public TiledNavMesh(float tileSize, uint agentTypeId)
    {
        NavigationGuards.RequirePositive(tileSize, nameof(tileSize));

        ulong handle = NativeMethods.acacia_nav3d_tiled_create(tileSize, agentTypeId);
        if (handle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to allocate native TiledNavMesh"));
        _handle = handle;
    }

    /// <summary>Uniform tile size in world units.</summary>
    public float TileSize
    {
        get
        {
            ThrowIfDisposed();
            unsafe
            {
                float size = 0f;
                byte ok = NativeMethods.acacia_nav3d_tiled_get_tile_size(_handle, (IntPtr)(&size));
                if (!NavigationGuards.ReadBoolByte(ok, nameof(TileSize)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe("acacia_nav3d_tiled_get_tile_size failed"));
                return size;
            }
        }
    }

    /// <summary>Agent type identifier shared by all tiles in this container.</summary>
    public uint AgentTypeId
    {
        get
        {
            ThrowIfDisposed();
            unsafe
            {
                uint id = 0;
                byte ok = NativeMethods.acacia_nav3d_tiled_get_agent_type_id(_handle, (IntPtr)(&id));
                if (!NavigationGuards.ReadBoolByte(ok, nameof(AgentTypeId)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe("acacia_nav3d_tiled_get_agent_type_id failed"));
                return id;
            }
        }
    }

    /// <summary>Monotonic mutation generation counter, bumped on tile loads and unloads.</summary>
    public ulong Generation
    {
        get
        {
            ThrowIfDisposed();
            unsafe
            {
                ulong generation = 0;
                byte ok = NativeMethods.acacia_nav3d_tiled_get_generation(_handle, (IntPtr)(&generation));
                if (!NavigationGuards.ReadBoolByte(ok, nameof(Generation)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe("acacia_nav3d_tiled_get_generation failed"));
                return generation;
            }
        }
    }

    /// <summary>Number of currently loaded tiles.</summary>
    public uint LoadedTileCount
    {
        get
        {
            ThrowIfDisposed();
            unsafe
            {
                uint count = 0;
                byte ok = NativeMethods.acacia_nav3d_tiled_loaded_tile_count(_handle, (IntPtr)(&count));
                if (!NavigationGuards.ReadBoolByte(ok, nameof(LoadedTileCount)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe("acacia_nav3d_tiled_loaded_tile_count failed"));
                return count;
            }
        }
    }

    /// <summary>Snapshot of currently loaded tile coordinates in deterministic order.</summary>
    public TileCoord[] LoadedTiles
    {
        get
        {
            ThrowIfDisposed();
            return ReadTileCoords(
                (ptr, cap, req) => NativeMethods.acacia_nav3d_tiled_loaded_tiles(_handle, ptr, cap, req),
                "acacia_nav3d_tiled_loaded_tiles failed");
        }
    }

    /// <summary>Whether the tile at <paramref name="coord"/> is currently loaded.</summary>
    public bool IsLoaded(TileCoord coord)
    {
        ThrowIfDisposed();
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav3d_tiled_is_loaded(_handle, coord.X, coord.Z),
            nameof(IsLoaded));
    }

    /// <summary>
    /// Fetch a handle to the loaded tile at <paramref name="coord"/>, or
    /// <c>null</c> when that coordinate is not loaded. Dispose the returned
    /// <see cref="NavMeshTile"/> when done.
    /// </summary>
    public NavMeshTile? Tile(TileCoord coord)
    {
        ThrowIfDisposed();
        unsafe
        {
            ulong tileHandle = 0;
            uint polygonCount = 0;
            NavigationGuards.ThrowIfFailed(
                NativeMethods.acacia_nav3d_tiled_get_tile(
                    _handle,
                    coord.X,
                    coord.Z,
                    (IntPtr)(&tileHandle),
                    (IntPtr)(&polygonCount)),
                "acacia_nav3d_tiled_get_tile failed");
            return tileHandle == 0 ? null : new NavMeshTile(tileHandle, coord, polygonCount);
        }
    }

    /// <summary>
    /// All currently loaded tiles whose world AABB overlaps
    /// <c>[min, max]</c>, in deterministic order.
    /// </summary>
    public TileCoord[] QueryTilesInAabb(Vector3 min, Vector3 max)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(min, nameof(min));
        NavigationGuards.RequireFinite(max, nameof(max));
        var ffiMin = new Vec3 { X = min.X, Y = min.Y, Z = min.Z };
        var ffiMax = new Vec3 { X = max.X, Y = max.Y, Z = max.Z };
        return ReadTileCoords(
            (ptr, cap, req) => NativeMethods.acacia_nav3d_tiled_query_tiles_in_aabb(
                _handle,
                ffiMin,
                ffiMax,
                ptr,
                cap,
                req),
            "acacia_nav3d_tiled_query_tiles_in_aabb failed");
    }

    /// <summary>World-space bounds of all loaded tiles, or <c>null</c> when empty.</summary>
    public Aabb3D? Bounds
    {
        get
        {
            ThrowIfDisposed();
            unsafe
            {
                Vec3 min = default;
                Vec3 max = default;
                byte hasBounds = NativeMethods.acacia_nav3d_tiled_get_bounds(
                    _handle,
                    (IntPtr)(&min),
                    (IntPtr)(&max));
                if (!NavigationGuards.ReadBoolByte(hasBounds, nameof(Bounds)))
                    return null;
                return new Aabb3D(new Vector3(min.X, min.Y, min.Z), new Vector3(max.X, max.Y, max.Z));
            }
        }
    }

    /// <summary>Whether both a streaming source and a streaming policy have been configured.</summary>
    public bool HasStreamingConfig
    {
        get
        {
            ThrowIfDisposed();
            return NavigationGuards.ReadBoolByte(
                NativeMethods.acacia_nav3d_tiled_has_streaming_config(_handle),
                nameof(HasStreamingConfig));
        }
    }

    /// <summary>Snapshot of tile coordinates currently pending streaming loads.</summary>
    public TileCoord[] PendingStreamingTiles
    {
        get
        {
            ThrowIfDisposed();
            return ReadTileCoords(
                (ptr, cap, req) => NativeMethods.acacia_nav3d_tiled_pending_streaming_tiles(_handle, ptr, cap, req),
                "acacia_nav3d_tiled_pending_streaming_tiles failed");
        }
    }

    private static TileCoord[] ReadTileCoords(
        Func<IntPtr, uint, IntPtr, StatusCode> reader,
        string errorMessage)
    {
        unsafe
        {
            uint capacity = 16;
            while (true)
            {
                var buffer = new FfiTileCoord[capacity];
                uint required = 0;
                fixed (FfiTileCoord* ptr = buffer)
                {
                    NavigationGuards.ThrowIfFailed(
                        reader((IntPtr)ptr, capacity, (IntPtr)(&required)),
                        errorMessage);
                }
                if (required > capacity)
                {
                    capacity = required;
                    continue;
                }
                var result = new TileCoord[required];
                for (int i = 0; i < result.Length; i++)
                    result[i] = new TileCoord(buffer[i].X, buffer[i].Z);
                return result;
            }
        }
    }

    /// <summary>
    /// Load a decoded <see cref="NavMeshTile"/> at its embedded coordinate.
    /// </summary>
    public void LoadTile(NavMeshTile tile)
    {
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(tile);
        byte ok = NativeMethods.acacia_nav3d_tiled_load_tile(_handle, tile.Handle, 0, 0, 0);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(LoadTile)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_tiled_load_tile failed"));
    }

    /// <summary>
    /// Load a decoded <see cref="NavMeshTile"/> at an explicit <paramref name="coord"/>.
    /// </summary>
    public void LoadTile(TileCoord coord, NavMeshTile tile)
    {
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(tile);
        byte ok = NativeMethods.acacia_nav3d_tiled_load_tile(_handle, tile.Handle, 1, coord.X, coord.Z);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(LoadTile)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_tiled_load_tile failed"));
    }

    /// <summary>
    /// Unload the tile at <paramref name="coord"/>. Returns <c>true</c> if a
    /// loaded tile was removed.
    /// </summary>
    public bool UnloadTile(TileCoord coord)
    {
        ThrowIfDisposed();
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav3d_tiled_unload_tile(_handle, coord.X, coord.Z),
            nameof(UnloadTile));
    }

    /// <summary>
    /// Install a streaming policy with default retry behaviour (no retries).
    /// </summary>
    public void SetStreamingPolicy(Vector3 anchor, float radius, int maxTiles)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(anchor, nameof(anchor));
        ValidateBasePolicy(radius, maxTiles);
        byte ok = NativeMethods.acacia_nav3d_tiled_set_streaming_policy(
            _handle,
            anchor.X,
            anchor.Y,
            anchor.Z,
            radius,
            (uint)maxTiles);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(SetStreamingPolicy)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_tiled_set_streaming_policy failed"));
    }

    /// <summary>
    /// Install a streaming policy with an explicit <see cref="TileRetryPolicy"/>.
    /// </summary>
    public void SetStreamingPolicy(
        Vector3 anchor,
        float radius,
        int maxTiles,
        TileRetryPolicy retryPolicy)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(anchor, nameof(anchor));
        ValidateBasePolicy(radius, maxTiles);
        if (!float.IsFinite(retryPolicy.BackoffMultiplier) || retryPolicy.BackoffMultiplier < 1f)
            throw new ArgumentOutOfRangeException(
                nameof(retryPolicy),
                retryPolicy.BackoffMultiplier,
                "TileRetryPolicy.BackoffMultiplier must be finite and >= 1.0.");
        if (retryPolicy.MaxBackoffMs < retryPolicy.InitialBackoffMs)
            throw new ArgumentOutOfRangeException(
                nameof(retryPolicy),
                retryPolicy.MaxBackoffMs,
                "TileRetryPolicy.MaxBackoffMs must be greater than or equal to InitialBackoffMs.");
        byte ok = NativeMethods.acacia_nav3d_tiled_set_streaming_policy_with_retry(
            _handle,
            anchor.X,
            anchor.Y,
            anchor.Z,
            radius,
            (uint)maxTiles,
            retryPolicy.MaxRetries,
            retryPolicy.InitialBackoffMs,
            retryPolicy.BackoffMultiplier,
            retryPolicy.MaxBackoffMs);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(SetStreamingPolicy)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_tiled_set_streaming_policy_with_retry failed"));
    }

    private static void ValidateBasePolicy(float radius, int maxTiles)
    {
        NavigationGuards.RequireNonNegative(radius, nameof(radius));
        if (maxTiles < 0)
            throw new ArgumentOutOfRangeException(
                nameof(maxTiles),
                maxTiles,
                "maxTiles must be non-negative.");
    }

    /// <summary>
    /// Install a <see cref="TileSource"/> on this tiled navmesh. Subsequent
    /// <see cref="TickStreaming"/> calls pull tiles from <paramref name="source"/>.
    /// </summary>
    public void SetStreamingSource(TileSource source)
    {
        ThrowIfDisposed();
        ArgumentNullException.ThrowIfNull(source);
        source.Install(_handle);
    }

    /// <summary>
    /// Drive the streaming subsystem one tick: spawn loads for any tile in
    /// range of the active policy, drain ready completions, and evict LRU
    /// tiles beyond <c>maxTiles</c>.
    /// </summary>
    public StreamingTickResult TickStreaming()
    {
        ThrowIfDisposed();
        uint loaded = 0;
        uint unloaded = 0;
        uint pending = 0;
        uint failed = 0;
        uint excessInRange = 0;
        byte ok;
        unsafe
        {
            ok = NativeMethods.acacia_nav3d_tiled_tick_streaming(
                _handle,
                (IntPtr)(&loaded),
                (IntPtr)(&unloaded),
                (IntPtr)(&pending),
                (IntPtr)(&failed),
                (IntPtr)(&excessInRange));
        }
        if (!NavigationGuards.ReadBoolByte(ok, nameof(TickStreaming)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav3d_tiled_tick_streaming failed"));
        return new StreamingTickResult(loaded, unloaded, pending, failed, excessInRange);
    }

    /// <summary>Release the native handle. Idempotent.</summary>
    public void Dispose()
    {
        if (_disposed)
            return;
        _disposed = true;
        if (_handle != 0)
        {
            NativeMethods.acacia_nav3d_tiled_destroy(_handle);
            _handle = 0;
        }
        GC.SuppressFinalize(this);
    }

    /// <summary>Defensive finalizer: never leak the native handle.</summary>
    ~TiledNavMesh()
    {
        if (_handle != 0)
        {
            NativeMethods.acacia_nav3d_tiled_destroy(_handle);
            _handle = 0;
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(TiledNavMesh));
    }

    internal ulong Handle
    {
        get
        {
            ThrowIfDisposed();
            return _handle;
        }
    }
}

/// <summary>
/// Counters returned by <see cref="TiledNavMesh.TickStreaming"/>. Mirrors
/// <c>acacia_navigation3d::StreamingTickResult</c>.
/// </summary>
public readonly struct StreamingTickResult
{
    public uint Loaded { get; }
    public uint Unloaded { get; }
    public uint Pending { get; }
    public uint Failed { get; }
    public uint ExcessInRange { get; }

    public StreamingTickResult(
        uint loaded,
        uint unloaded,
        uint pending,
        uint failed,
        uint excessInRange)
    {
        Loaded = loaded;
        Unloaded = unloaded;
        Pending = pending;
        Failed = failed;
        ExcessInRange = excessInRange;
    }

    public bool IsSteadyState =>
        Loaded == 0 && Unloaded == 0 && Pending == 0 && Failed == 0 && ExcessInRange == 0;
}

/// <summary>
/// Exponential-backoff retry behaviour applied to transient
/// <see cref="TileSource"/> failures. Mirrors
/// <c>acacia_navigation3d::TileRetryPolicy</c>.
/// </summary>
public readonly struct TileRetryPolicy
{
    public uint MaxRetries { get; }
    public uint InitialBackoffMs { get; }
    public float BackoffMultiplier { get; }
    public uint MaxBackoffMs { get; }

    public TileRetryPolicy(
        uint maxRetries,
        uint initialBackoffMs,
        float backoffMultiplier,
        uint maxBackoffMs)
    {
        MaxRetries = maxRetries;
        InitialBackoffMs = initialBackoffMs;
        BackoffMultiplier = backoffMultiplier;
        MaxBackoffMs = maxBackoffMs;
    }

    public static TileRetryPolicy Default => new(0u, 100u, 2.0f, 5000u);
}
