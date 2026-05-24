#nullable enable
using System.Numerics;
using System.Runtime.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// Handle-owning wrapper over a tiled navmesh container. Mirrors the script-side
/// surface exposed by <c>acacia_tiled_nav_*</c>: stream tile blobs in/out and
/// pathfind across the loaded set.
///
/// Unlike the static <see cref="NavMesh"/> facade (which targets the engine's
/// world-resident navmeshes), this is an isolated instance and must be
/// <see cref="IDisposable">disposed</see> to release the native handle.
/// </summary>
public sealed class TiledNavMesh : IDisposable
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
    public TiledNavMesh(float tileSize, uint agentTypeId)
    {
        if (!(tileSize > 0f))
            throw new ArgumentOutOfRangeException(
                nameof(tileSize),
                tileSize,
                "tileSize must be > 0.");

        ulong handle = NativeMethods.acacia_tiled_nav_create(tileSize, agentTypeId);
        if (handle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to allocate native TiledNavMesh"));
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
        return NativeMethods.acacia_tiled_nav_unload_tile(_handle, x, z) != 0;
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/> across the loaded tile set. Returns
    /// <c>false</c> when no path exists (and writes <see cref="NavPath.Empty"/>
    /// into <paramref name="path"/>).
    /// </summary>
    public bool TryFindPath(Vector3 start, Vector3 goal, out NavPath path)
    {
        ThrowIfDisposed();
        unsafe
        {
            var ffiStart = ToVec3(start);
            var ffiGoal = ToVec3(goal);

            // Grow the buffer until it fits the path. Doubling keeps the
            // amortised cost O(N) and handles the common case (small paths)
            // in a single native call. Mirrors the NavMesh.FindPath loop.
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
                if (written == NavPath.TruncatedCode)
                {
                    capacity = GrowCapacity(capacity);
                    continue;
                }
                if (written < 0)
                {
                    path = NavPath.Empty;
                    return false;
                }
                if (count == 0)
                {
                    path = NavPath.Empty;
                    return false;
                }

                var waypoints = new Vector3[written];
                for (int i = 0; i < written; i++)
                    waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
                path = new NavPath(waypoints, isComplete != 0, totalLength);
                return true;
            }
            path = NavPath.Empty;
            return false;
        }
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/>. Throws when no path exists.
    /// </summary>
    /// <exception cref="InvalidOperationException">No path was found.</exception>
    public NavPath FindPath(Vector3 start, Vector3 goal)
    {
        if (!TryFindPath(start, goal, out NavPath path))
            throw new InvalidOperationException(
                $"No path from {start} to {goal} on the loaded tile set.");
        return path;
    }

    /// <summary>
    /// Register this tiled navmesh with the world's NavigationWorld so spawned
    /// <see cref="NavMeshAgent"/>s of <paramref name="agentTypeId"/> pathfind
    /// against it. Tile loads and unloads on this instance are visible to ECS
    /// agents on the next system tick. Returns <c>true</c> on success.
    /// </summary>
    /// <exception cref="ObjectDisposedException">This instance is disposed.</exception>
    public bool RegisterAsAgentMesh(uint agentTypeId)
    {
        ThrowIfDisposed();
        return NativeMethods.acacia_nav_world_register_tiled(agentTypeId, _handle) != 0;
    }

    /// <summary>
    /// Unregister the tiled navmesh previously registered for
    /// <paramref name="agentTypeId"/>. Returns <c>true</c> if an entry was
    /// removed; <c>false</c> when no tiled navmesh was registered for that
    /// agent type.
    /// </summary>
    public static bool UnregisterAgentMesh(uint agentTypeId)
    {
        return NativeMethods.acacia_nav_world_unregister_tiled(agentTypeId) != 0;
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
    ~TiledNavMesh()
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
            throw new ObjectDisposedException(nameof(TiledNavMesh));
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
/// Mirrors the constants in <c>crates/acacia-scripting-ffi/src/ffi/navigation_tiled.rs</c>.
/// </summary>
internal static class NavigationErrorCodes
{
    internal const int InvalidArg = -2;
    internal const int InvalidHandle = -4;
}
