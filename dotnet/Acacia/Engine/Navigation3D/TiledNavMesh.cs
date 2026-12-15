#nullable enable
using System.Numerics;
using System.Runtime.CompilerServices;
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
    public bool UnloadTile(TileCoord coord) => UnloadTile(coord.X, coord.Z);

    /// <summary>
    /// Unload the tile at <paramref name="x"/>,<paramref name="z"/>. Returns
    /// <c>true</c> if the tile was loaded and is now removed.
    /// </summary>
    public bool UnloadTile(int x, int z)
    {
        ThrowIfDisposed();
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav3d_tiled_unload_tile(_handle, x, z),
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
