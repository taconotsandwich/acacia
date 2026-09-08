#nullable enable
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Engine.Navigation;

/// <summary>
/// Handle-owning wrapper over a tiled navmesh container. Mirrors the script-side
/// surface exposed by <c>acacia_tiled_nav_*</c>: stream tile blobs in/out and
/// pathfind across the loaded set.
///
/// Unlike the static <see cref="NavMesh"/> facade (which targets the engine's
/// world-resident navmeshes), this is an isolated instance and must be
/// <see cref="IDisposable">disposed</see> to release the native handle.
/// </summary>
public sealed class TiledNavMesh3D : IDisposable
{
    /// <summary>Initial path-waypoint buffer size. Doubled on truncation.</summary>
    private const uint InitialPathCapacity = 64;

    private ulong _handle;
    private bool _disposed;

    /// <summary>
    /// Create a tiled navmesh that holds tiles of size
    /// <paramref name="tileSize"/> world units (square footprint) for the given
    /// <paramref name="agentTypeId"/>.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="tileSize"/> is not strictly positive.
    /// </exception>
    /// <exception cref="InvalidOperationException">
    /// The native allocator returned a zero handle.
    /// </exception>
    public TiledNavMesh3D(float tileSize, uint agentTypeId)
    {
        NavigationGuards.RequirePositive(tileSize, nameof(tileSize));

        ulong handle = NativeMethods.acacia_tiled_nav_create(tileSize, agentTypeId);
        if (handle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to allocate native TiledNavMesh3D"));
        _handle = handle;
    }

    /// <summary>
    /// Load an ATIL-encoded tile blob. Returns the tile's x coordinate on
    /// success.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    /// <exception cref="ArgumentException">
    /// <paramref name="bytes"/> is empty or could not be decoded.
    /// </exception>
    /// <exception cref="InvalidOperationException">
    /// The native call reported an unexpected error code.
    /// </exception>
    public int LoadTile(ReadOnlySpan<byte> bytes)
    {
        ThrowIfDisposed();
        if (bytes.IsEmpty)
            throw new ArgumentException("Tile bytes must not be empty.", nameof(bytes));

        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                int rc = NativeMethods.acacia_tiled_nav_load_tile_from_bytes(
                    _handle,
                    (IntPtr)ptr,
                    (uint)bytes.Length);
                if (rc >= 0)
                    return rc;
                if (rc == NavigationErrorCodes.InvalidArg)
                    throw new ArgumentException(
                        NativeErrors.Describe("Failed to decode tile blob"),
                        nameof(bytes));
                throw new InvalidOperationException(
                    NativeErrors.Describe($"acacia_tiled_nav_load_tile_from_bytes failed (rc={rc})"));
            }
        }
    }

    /// <summary>
    /// Unload the tile at <paramref name="x"/>,<paramref name="z"/>. Returns
    /// <c>true</c> if the tile was loaded and is now removed; <c>false</c> if
    /// the tile was not present.
    /// </summary>
    public bool UnloadTile(int x, int z)
    {
        ThrowIfDisposed();
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_tiled_nav_unload_tile(_handle, x, z),
            nameof(UnloadTile));
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/> across the loaded tile set. Returns
    /// <c>false</c> when no path exists (and writes <see cref="NavPath3D.Empty"/>
    /// into <paramref name="path"/>).
    /// </summary>
    public bool TryFindPath(Vector3 start, Vector3 goal, out NavPath3D path)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        unsafe
        {
            var ffiStart = ToVec3(start);
            var ffiGoal = ToVec3(goal);

            // Grow the buffer until it fits the path. Doubling keeps the
            // amortised cost O(N) and handles the common case (small paths)
            // in a single native call. Mirrors the NavMesh3D.FindPath loop.
            uint capacity = InitialPathCapacity;
            while (capacity > 0)
            {
                var buffer = new Vec3[capacity];
                uint count = 0;
                byte isComplete = 0;
                float totalLength = 0f;
                int written;
                fixed (Vec3* ptr = buffer)
                {
                    written = NativeMethods.acacia_tiled_nav_find_path(
                        _handle,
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
                    capacity = GrowCapacity(capacity);
                    continue;
                }
                if (written < 0)
                {
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"acacia_tiled_nav_find_path failed (rc={written})"));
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
            throw new InvalidOperationException("Tiled nav path capacity exceeded uint range.");
        }
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/>. Throws when no path exists.
    /// </summary>
    /// <exception cref="InvalidOperationException">No path was found.</exception>
    public NavPath3D FindPath(Vector3 start, Vector3 goal)
    {
        if (!TryFindPath(start, goal, out NavPath3D path))
            throw new InvalidOperationException(
                $"No path from {start} to {goal} on the loaded tile set.");
        return path;
    }

    /// <summary>
    /// Register this tiled navmesh with the world's NavigationWorld so spawned
    /// <c>NavMeshAgent3D</c>s of <paramref name="agentTypeId"/> pathfind
    /// against it. Tile loads and unloads on this instance are visible to ECS
    /// agents on the next system tick. Returns <c>true</c> on success.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    public bool RegisterAsAgentMesh(uint agentTypeId)
    {
        ThrowIfDisposed();
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav_world_register_tiled(agentTypeId, _handle),
            nameof(RegisterAsAgentMesh));
    }

    /// <summary>
    /// Unregister the tiled navmesh previously registered for
    /// <paramref name="agentTypeId"/>. Returns <c>true</c> if an entry was
    /// removed; <c>false</c> when no tiled navmesh was registered for that
    /// agent type.
    /// </summary>
    public static bool UnregisterAgentMesh(uint agentTypeId)
    {
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav_world_unregister_tiled(agentTypeId),
            nameof(UnregisterAgentMesh));
    }

    /// <summary>
    /// Install a streaming policy on this tiled navmesh with default retry
    /// behaviour (no retries on transient source failures). Subsequent
    /// calls to <see cref="TickStreaming"/> drive tile load/unload based on
    /// distance from <paramref name="anchor"/> with the given prefetch
    /// <paramref name="radius"/> (world units) and ceiling
    /// <paramref name="maxTiles"/> (LRU eviction beyond budget).
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="radius"/> is not finite or is negative.
    /// </exception>
    /// <exception cref="InvalidOperationException">
    /// The native call rejected the policy.
    /// </exception>
    public void SetStreamingPolicy(Vector3 anchor, float radius, int maxTiles)
    {
        ThrowIfDisposed();
        NavigationGuards.RequireFinite(anchor, nameof(anchor));
        ValidateBasePolicy(radius, maxTiles);
        byte ok = NativeMethods.acacia_tiled_nav_set_streaming_policy(
            _handle,
            anchor.X,
            anchor.Y,
            anchor.Z,
            radius,
            (uint)maxTiles);
        if (!NavigationGuards.ReadBoolByte(ok, nameof(SetStreamingPolicy)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_tiled_nav_set_streaming_policy failed"));
    }

    /// <summary>
    /// Install a streaming policy with an explicit
    /// <see cref="TileRetryPolicy"/>. Use this overload to opt into
    /// exponential-backoff retries on transient TileSource failures (e.g.
    /// slow disks, flaky network mounts). When retries are exhausted the
    /// load is reported as failed via <see cref="StreamingTickResult.Failed"/>.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="radius"/> is not finite, is negative, or the retry
    /// policy fields are out of range.
    /// </exception>
    /// <exception cref="InvalidOperationException">
    /// The native call rejected the policy.
    /// </exception>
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
        byte ok = NativeMethods.acacia_tiled_nav_set_streaming_policy_with_retry(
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
                NativeErrors.Describe("acacia_tiled_nav_set_streaming_policy_with_retry failed"));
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
    /// Install a filesystem-backed TileSource on this tiled navmesh. Tile
    /// blobs are read from
    /// <c><paramref name="tileDirectory"/>/tile_&lt;x&gt;_&lt;z&gt;.atil</c>
    /// at runtime by <see cref="TickStreaming"/>.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    /// <exception cref="ArgumentNullException"><paramref name="tileDirectory"/> is null.</exception>
    /// <exception cref="InvalidOperationException">
    /// The native call rejected the source.
    /// </exception>
    public void SetFilesystemSource(string tileDirectory)
    {
        ThrowIfDisposed();
        ArgumentException.ThrowIfNullOrWhiteSpace(tileDirectory);

        // Convert the managed string to a NUL-terminated UTF-8 buffer that
        // we pin for the duration of the native call.
        byte[] utf8 = Encoding.UTF8.GetBytes(tileDirectory);
        byte[] terminated = new byte[utf8.Length + 1];
        Array.Copy(utf8, terminated, utf8.Length);

        unsafe
        {
            fixed (byte* ptr = terminated)
            {
                byte ok = NativeMethods.acacia_tiled_nav_set_filesystem_source(
                    _handle,
                    (IntPtr)ptr);
                if (!NavigationGuards.ReadBoolByte(ok, nameof(SetFilesystemSource)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            "acacia_tiled_nav_set_filesystem_source failed"));
            }
        }
    }

    /// <summary>
    /// Drive the streaming subsystem one tick: spawn loads for any tile in
    /// range of the active policy, drain ready completions, and evict LRU
    /// tiles beyond <c>maxTiles</c>. Idempotent in steady state.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    /// <exception cref="InvalidOperationException">
    /// The native call returned false (invalid handle).
    /// </exception>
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
            ok = NativeMethods.acacia_tiled_nav_tick_streaming(
                _handle,
                (IntPtr)(&loaded),
                (IntPtr)(&unloaded),
                (IntPtr)(&pending),
                (IntPtr)(&failed),
                (IntPtr)(&excessInRange));
        }
        if (!NavigationGuards.ReadBoolByte(ok, nameof(TickStreaming)))
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_tiled_nav_tick_streaming failed"));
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
            NativeMethods.acacia_tiled_nav_destroy(_handle);
            _handle = 0;
        }
        GC.SuppressFinalize(this);
    }

    /// <summary>Defensive finalizer: never leak the native handle.</summary>
    ~TiledNavMesh3D()
    {
        if (_handle != 0)
        {
            NativeMethods.acacia_tiled_nav_destroy(_handle);
            _handle = 0;
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private void ThrowIfDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(TiledNavMesh3D));
    }

    private static uint GrowCapacity(uint capacity)
    {
        if (capacity > uint.MaxValue / 2)
            throw new InvalidOperationException("Tiled nav path capacity exceeded uint range.");
        return capacity * 2;
    }

    private static Vec3 ToVec3(Vector3 v) => new() { X = v.X, Y = v.Y, Z = v.Z };
}

/// <summary>
/// Negative status codes returned by the <c>acacia_tiled_nav_*</c> FFI.
/// Mirrors the constants in <c>crates/acacia-navigation-core/src/ffi.rs</c>.
/// </summary>
internal static class NavigationErrorCodes
{
    internal const int InvalidArg = -2;
    internal const int NoWorld = -3;
    internal const int InvalidHandle = -4;
}

/// <summary>
/// Counters returned by <see cref="TiledNavMesh3D.TickStreaming"/>. Mirrors
/// <c>acacia_navigation_core::StreamingTickResult</c>: tiles loaded, tiles
/// unloaded, tiles still pending after the tick, tiles whose load failed
/// (the source returned an error or the bytes did not decode), and the
/// budget-conflict signal <see cref="ExcessInRange"/>.
/// </summary>
public readonly struct StreamingTickResult
{
    /// <summary>Tiles successfully loaded this tick.</summary>
    public uint Loaded { get; }

    /// <summary>Tiles unloaded this tick (LRU eviction or out-of-range).</summary>
    public uint Unloaded { get; }

    /// <summary>Tiles still in flight at the end of this tick.</summary>
    public uint Pending { get; }

    /// <summary>Tiles whose load failed this tick.</summary>
    public uint Failed { get; }

    /// <summary>
    /// Number of in-range tiles that exceed <c>maxTiles</c> for the active
    /// policy. A non-zero value means the eviction pass cannot get the
    /// loaded set under budget without dropping tiles inside the prefetch
    /// sphere -- raise <c>maxTiles</c> or shrink the prefetch radius to
    /// clear the conflict.
    /// </summary>
    public uint ExcessInRange { get; }

    /// <summary>Construct a result from raw counters.</summary>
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

    /// <summary>
    /// Whether the streaming subsystem is idle this tick (nothing loaded,
    /// nothing unloaded, nothing pending, nothing failed, and no in-range
    /// budget conflict). Useful as a completion predicate when prefetching
    /// tiles up-front.
    /// </summary>
    public bool IsSteadyState =>
        Loaded == 0 && Unloaded == 0 && Pending == 0 && Failed == 0 && ExcessInRange == 0;
}

/// <summary>
/// Exponential-backoff retry behaviour applied to transient
/// <c>TileSource</c> failures. Mirrors
/// <c>acacia_navigation_core::TileRetryPolicy</c>.
/// </summary>
/// <remarks>
/// Each failure increments the per-tile attempt counter; while
/// <c>attempts &lt;= MaxRetries</c>, the streaming subsystem schedules a
/// delayed retry. Delay for attempt <c>n</c> is
/// <c>min(InitialBackoffMs * BackoffMultiplier^n, MaxBackoffMs)</c>
/// milliseconds. <c>MaxRetries = 0</c> preserves the prior single-attempt
/// behaviour: any failure is immediate and terminal.
/// </remarks>
public readonly struct TileRetryPolicy
{
    /// <summary>Maximum number of retry attempts after the initial failure.</summary>
    public uint MaxRetries { get; }
    /// <summary>First-retry delay in milliseconds.</summary>
    public uint InitialBackoffMs { get; }
    /// <summary>Multiplier applied per attempt. Must be finite and &gt;= 1.0.</summary>
    public float BackoffMultiplier { get; }
    /// <summary>Cap on the per-retry delay in milliseconds.</summary>
    public uint MaxBackoffMs { get; }

    /// <summary>Construct a retry policy from raw fields.</summary>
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

    /// <summary>
    /// Default retry policy: zero retries (a single failure is terminal),
    /// 100ms initial backoff, doubling per attempt, capped at 5000ms.
    /// </summary>
    public static TileRetryPolicy Default => new(0u, 100u, 2.0f, 5000u);
}
