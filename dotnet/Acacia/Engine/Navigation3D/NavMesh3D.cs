#nullable enable
using System.Numerics;
using System.Threading;
using System.Threading.Tasks;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// 3D navigation queries against the loaded navmeshes, using XYZ world
/// coordinates. Mirrors the query surface of <c>UnityEngine.AI.NavMesh</c>.
/// Use a <c>NavMeshAgent3D</c> on a node for path-following; this class is
/// for one-off queries and 3D tiled baking. Area costs live on
/// <see cref="NavMesh"/>.
/// </summary>
public static class NavMesh3D
{
    /// <summary>
    /// Bake a tile-aware navmesh from a <see cref="NavMeshBuilder3D"/> that has
    /// already been populated with surfaces / obstacles / area modifiers /
    /// off-mesh links. The resulting tiles are loaded into a fresh
    /// <see cref="TiledNavMesh3D"/>; the caller takes ownership and is
    /// responsible for disposing it.
    /// </summary>
    /// <param name="builder">Staged bake input. Must not be disposed.</param>
    /// <param name="settings">Bake settings; pass <see cref="NavMesh.DefaultBakeSettings"/> for the spec defaults.</param>
    /// <param name="tileSize">Uniform tile footprint (world units, &gt; 0).</param>
    /// <param name="agentTypeId">Agent type identifier; baked into the tile metadata.</param>
    /// <exception cref="ArgumentNullException">builder is null.</exception>
    /// <exception cref="ArgumentOutOfRangeException">tileSize is not strictly positive.</exception>
    /// <exception cref="InvalidOperationException">The native bake call failed.</exception>
    public static TiledNavMesh3D BakeTiled(
        NavMeshBuilder3D builder,
        FfiNavMeshBakeSettings settings,
        float tileSize,
        uint agentTypeId = 0u)
    {
        if (builder is null) throw new ArgumentNullException(nameof(builder));
        NavigationGuards.RequirePositive(tileSize, nameof(tileSize));
        NavigationGuards.RequireBakeSettings(settings, nameof(settings));

        ulong iterHandle = NativeMethods.acacia_nav_builder_bake_tiled(
            builder.Handle,
            settings,
            tileSize,
            agentTypeId);
        if (iterHandle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav_builder_bake_tiled returned 0"));

        TiledNavMesh3D? mesh = null;
        try
        {
            int count = NativeMethods.acacia_nav_bake_tiled_count(iterHandle);
            if (count < 0)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"acacia_nav_bake_tiled_count returned {count}"));

            mesh = new TiledNavMesh3D(tileSize, agentTypeId);
            for (uint i = 0; i < (uint)count; i++)
            {
                int x = 0;
                int z = 0;
                uint byteLen = 0;
                byte ok;
                unsafe
                {
                    ok = NativeMethods.acacia_nav_bake_tiled_get_tile(
                        iterHandle,
                        i,
                        (IntPtr)(&x),
                        (IntPtr)(&z),
                        (IntPtr)(&byteLen));
                }
                if (!NavigationGuards.ReadBoolByte(ok, nameof(NativeMethods.acacia_nav_bake_tiled_get_tile)))
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"acacia_nav_bake_tiled_get_tile failed at index {i}"));

                var buffer = new byte[byteLen];
                int written;
                unsafe
                {
                    fixed (byte* bufPtr = buffer)
                    {
                        written = NativeMethods.acacia_nav_bake_tiled_copy_bytes(
                            iterHandle,
                            i,
                            (IntPtr)bufPtr,
                            byteLen);
                    }
                }
                if (written < 0 || (uint)written != byteLen)
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            $"acacia_nav_bake_tiled_copy_bytes failed at index {i} (rc={written})"));

                mesh.LoadTile(buffer);
            }

            // Reaching here transfers ownership of `mesh` to the caller.
            var result = mesh;
            mesh = null;
            return result;
        }
        finally
        {
            NativeMethods.acacia_nav_bake_tiled_destroy(iterHandle);
            mesh?.Dispose();
        }
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/>. Returns <see cref="NavPath3D.Empty"/> when no
    /// path exists.
    /// </summary>
    public static NavPath3D FindPath(Vector3 start, Vector3 goal, int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        unsafe
        {
            var ffiStart = ToVec3(start);
            var ffiGoal = ToVec3(goal);

            // Grow the buffer until it fits the path. Doubling keeps the
            // amortised cost O(N) and handles the common case (small paths)
            // in a single native call.
            uint capacity = 64;
            while (capacity > 0)
            {
                var buffer = new Vec3[capacity];
                uint count = 0;
                byte isComplete = 0;
                float totalLength = 0f;
                int written;
                fixed (Vec3* ptr = buffer)
                {
                    written = NativeMethods.acacia_nav_find_path(
                        ffiStart,
                        ffiGoal,
                        agent,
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
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"NavMesh3D.FindPath failed (rc={written})"));
                if (count == 0)
                    return NavPath3D.Empty;

                var waypoints = new Vector3[written];
                for (int i = 0; i < written; i++)
                    waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
                NavigationGuards.RequireNonNegative(totalLength, nameof(FindPath));
                return new NavPath3D(
                    waypoints,
                    NavigationGuards.ReadBoolByte(isComplete, nameof(FindPath)),
                    totalLength);
            }
            return NavPath3D.Empty;
        }
    }

    /// <summary>
    /// Asynchronously compute a path. The returned <see cref="Task{TResult}"/>
    /// resolves on the engine main loop once the background pathfind completes.
    /// </summary>
    public static Task<NavPath3D> FindPathAsync(
        Vector3 start,
        Vector3 goal,
        int agentTypeId = 0,
        CancellationToken cancellationToken = default)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        ulong handle = NativeMethods.acacia_nav_find_path_async(
            ToVec3(start),
            ToVec3(goal),
            agent);
        if (handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Asynchronous nav path request failed"));

        var tcs = new TaskCompletionSource<NavPath3D>(TaskCreationOptions.RunContinuationsAsynchronously);

        var pending = new PendingContinuation(
            predicate: () =>
            {
                if (cancellationToken.IsCancellationRequested)
                {
                    NativeMethods.acacia_nav_path_handle_destroy(handle);
                    tcs.TrySetCanceled(cancellationToken);
                    return true;
                }
                return NavigationGuards.ReadBoolByte(
                    NativeMethods.acacia_nav_path_handle_is_complete(handle),
                    nameof(NativeMethods.acacia_nav_path_handle_is_complete));
            },
            entityBits: 0,
            ct: cancellationToken);
        pending.Register(() =>
        {
            if (tcs.Task.IsCompleted)
                return;
            NavPath3D path = TakePathFromHandle(handle);
            NativeMethods.acacia_nav_path_handle_destroy(handle);
            tcs.TrySetResult(path);
        });
        ContinuationScheduler.Add(pending);
        return tcs.Task;
    }

    /// <summary>
    /// Find the nearest point on the navmesh within <paramref name="maxDistance"/>
    /// of <paramref name="worldPos"/>. Returns false when no point is within range.
    /// </summary>
    public static bool SamplePosition(
        Vector3 worldPos,
        float maxDistance,
        out NavMeshHit3D result,
        int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(worldPos, nameof(worldPos));
        NavigationGuards.RequireNonNegative(maxDistance, nameof(maxDistance));
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        unsafe
        {
            FfiNavMeshHit ffiHit = default;
            byte ok = NativeMethods.acacia_nav_sample_position(
                ToVec3(worldPos),
                maxDistance,
                agent,
                (IntPtr)(&ffiHit));
            if (!NavigationGuards.ReadBoolByte(ok, nameof(NativeMethods.acacia_nav_sample_position)))
            {
                result = default;
                return false;
            }
            result = ToNavMeshHit(ffiHit);
            return true;
        }
    }

    /// <summary>
    /// Whether <paramref name="goal"/> is reachable from <paramref name="start"/>
    /// for the given agent type.
    /// </summary>
    public static bool IsReachable(Vector3 start, Vector3 goal, int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav_is_reachable(
                ToVec3(start),
                ToVec3(goal),
                agent),
            nameof(NativeMethods.acacia_nav_is_reachable));
    }

    /// <summary>
    /// Trace a ray across the navmesh surface. Returns true if the ray hit a
    /// boundary edge (left the mesh) and writes the exit point into
    /// <paramref name="hit"/>.
    /// </summary>
    public static bool Raycast(Vector3 start, Vector3 end, out NavMeshHit3D hit, int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(end, nameof(end));
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        unsafe
        {
            FfiNavMeshHit ffiHit = default;
            byte didHit = NativeMethods.acacia_nav_raycast(
                ToVec3(start),
                ToVec3(end),
                agent,
                (IntPtr)(&ffiHit));
            if (!NavigationGuards.ReadBoolByte(didHit, nameof(NativeMethods.acacia_nav_raycast)))
            {
                hit = default;
                return false;
            }
            hit = ToNavMeshHit(ffiHit);
            return true;
        }
    }

    private static uint GrowCapacity(uint capacity)
    {
        if (capacity > uint.MaxValue / 2)
            throw new InvalidOperationException("Nav path capacity exceeded uint range.");
        return capacity * 2;
    }

    private static unsafe NavPath3D TakePathFromHandle(ulong handle)
    {
        // The native registry keeps the result available for repeated
        // try_take calls until the handle is destroyed, so we can grow.
        uint capacity = 64;
        while (capacity > 0)
        {
            var buffer = new Vec3[capacity];
            uint count = 0;
            byte isComplete = 0;
            float totalLength = 0f;
            int written;
            fixed (Vec3* ptr = buffer)
            {
                written = NativeMethods.acacia_nav_path_handle_try_take(
                    handle,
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
                throw new InvalidOperationException(
                    NativeErrors.Describe($"NavMesh3D async path read failed (rc={written})"));
            if (count == 0)
                return NavPath3D.Empty;

            var waypoints = new Vector3[written];
            for (int i = 0; i < written; i++)
                waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
            NavigationGuards.RequireNonNegative(totalLength, nameof(TakePathFromHandle));
            return new NavPath3D(
                waypoints,
                NavigationGuards.ReadBoolByte(isComplete, nameof(TakePathFromHandle)),
                totalLength);
        }
        return NavPath3D.Empty;
    }

    private static Vec3 ToVec3(Vector3 v) => new() { X = v.X, Y = v.Y, Z = v.Z };

    private static NavMeshHit3D ToNavMeshHit(FfiNavMeshHit hit) =>
        new(
            new Vector3(hit.Position.X, hit.Position.Y, hit.Position.Z),
            new Vector3(hit.Normal.X, hit.Normal.Y, hit.Normal.Z),
            hit.Distance,
            (int)hit.Area);
}
