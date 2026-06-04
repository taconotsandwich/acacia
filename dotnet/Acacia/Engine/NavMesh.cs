#nullable enable
using System.Numerics;
using System.Threading;
using System.Threading.Tasks;

namespace Acacia.Engine;

/// <summary>
/// Provides static navigation queries against the loaded navmeshes. Mirrors
/// <c>UnityEngine.AI.NavMesh</c>. Use a <see cref="NavMeshAgent3D"/> on a
/// node for path-following; this class is for one-off queries.
/// </summary>
public static class NavMesh
{
    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/>. Returns <see cref="NavPath.Empty"/> when no
    /// path exists.
    /// </summary>
    public static NavPath FindPath(Vector3 start, Vector3 goal, int agentTypeId = 0)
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
                if (written == NavPath.TruncatedCode)
                {
                    capacity = GrowCapacity(capacity);
                    continue;
                }
                if (written < 0)
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"NavMesh.FindPath failed (rc={written})"));
                if (count == 0)
                    return NavPath.Empty;

                var waypoints = new Vector3[written];
                for (int i = 0; i < written; i++)
                    waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
                NavigationGuards.RequireNonNegative(totalLength, nameof(FindPath));
                return new NavPath(
                    waypoints,
                    NavigationGuards.ReadBoolByte(isComplete, nameof(FindPath)),
                    totalLength);
            }
            return NavPath.Empty;
        }
    }

    private static uint GrowCapacity(uint capacity)
    {
        if (capacity > uint.MaxValue / 2)
            throw new InvalidOperationException("Nav path capacity exceeded uint range.");
        return capacity * 2;
    }

    /// <summary>
    /// Asynchronously compute a path. The returned <see cref="Task{TResult}"/>
    /// resolves on the engine main loop once the background pathfind completes.
    /// </summary>
    public static Task<NavPath> FindPathAsync(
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

        var tcs = new TaskCompletionSource<NavPath>(TaskCreationOptions.RunContinuationsAsynchronously);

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
            NavPath path = TakePathFromHandle(handle);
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
        out NavMeshHit result,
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
    public static bool Raycast(Vector3 start, Vector3 end, out NavMeshHit hit, int agentTypeId = 0)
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

    /// <summary>
    /// Override the traversal cost for the given navmesh area on agent type 0.
    /// </summary>
    public static void SetAreaCost(int areaIndex, float cost) => SetAreaCost(0, areaIndex, cost);

    /// <summary>Override the traversal cost for the given navmesh area on the given agent type.</summary>
    public static void SetAreaCost(int agentTypeId, int areaIndex, float cost)
    {
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        uint area = NavigationGuards.RequireAreaIndex(areaIndex, nameof(areaIndex));
        NavigationGuards.RequireAreaCost(cost, nameof(cost));
        ThrowIfFailed(
            NativeMethods.acacia_nav_set_area_cost(agent, area, cost),
            "Area cost write failed");
    }

    /// <summary>Read the current traversal cost for the given navmesh area on agent type 0.</summary>
    public static float GetAreaCost(int areaIndex) => GetAreaCost(0, areaIndex);

    /// <summary>Read the current traversal cost for the given navmesh area on the given agent type.</summary>
    public static float GetAreaCost(int agentTypeId, int areaIndex)
    {
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        uint area = NavigationGuards.RequireAreaIndex(areaIndex, nameof(areaIndex));
        float cost = NativeMethods.acacia_nav_get_area_cost(agent, area);
        NavigationGuards.RequireAreaCost(cost, nameof(GetAreaCost));
        return cost;
    }

    /// <summary>
    /// Bake a tile-aware navmesh (wrap-and-split) from the supplied triangle
    /// surface, then load the resulting tiles into a fresh
    /// <see cref="TiledNavMesh"/> and return it. The caller takes ownership of
    /// the returned mesh and is responsible for disposing it.
    /// </summary>
    /// <param name="vertices">Triangle vertices in world space.</param>
    /// <param name="indices">Triangle indices (three per triangle).</param>
    /// <param name="settings">Bake settings; pass <see cref="DefaultBakeSettings"/> for the spec defaults.</param>
    /// <param name="tileSize">Uniform tile footprint (world units, &gt; 0).</param>
    /// <param name="agentTypeId">Agent type identifier; baked into the tile metadata.</param>
    /// <exception cref="ArgumentOutOfRangeException">tileSize is not strictly positive.</exception>
    /// <exception cref="ArgumentException">vertices or indices is empty.</exception>
    /// <exception cref="InvalidOperationException">The native bake call failed.</exception>
    public static TiledNavMesh BakeTiled(
        Vector3[] vertices,
        uint[] indices,
        FfiNavMeshBakeSettings settings,
        float tileSize,
        uint agentTypeId = 0u)
    {
        if (vertices is null) throw new ArgumentNullException(nameof(vertices));
        if (indices is null) throw new ArgumentNullException(nameof(indices));
        if (vertices.Length == 0)
            throw new ArgumentException("vertices must not be empty.", nameof(vertices));
        if (indices.Length == 0)
            throw new ArgumentException("indices must not be empty.", nameof(indices));
        NavigationGuards.RequirePositive(tileSize, nameof(tileSize));
        NavigationGuards.RequireBakeSettings(settings, nameof(settings));
        NavigationGuards.RequireTriangleIndices(indices, vertices.Length, nameof(indices));

        // Re-pack the managed Vector3 array into the FFI Vec3 layout so the
        // native side can read it directly via *const Vec3.
        var ffiVerts = new Vec3[vertices.Length];
        for (int i = 0; i < vertices.Length; i++)
        {
            NavigationGuards.RequireFinite(vertices[i], nameof(vertices));
            ffiVerts[i] = new Vec3 { X = vertices[i].X, Y = vertices[i].Y, Z = vertices[i].Z };
        }

        ulong handle;
        unsafe
        {
            fixed (Vec3* vPtr = ffiVerts)
            fixed (uint* iPtr = indices)
            {
                handle = NativeMethods.acacia_nav_bake_tiled(
                    (IntPtr)vPtr,
                    (uint)ffiVerts.Length,
                    (IntPtr)iPtr,
                    (uint)indices.Length,
                    settings,
                    tileSize,
                    agentTypeId);
            }
        }
        if (handle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe("acacia_nav_bake_tiled returned 0"));

        TiledNavMesh? mesh = null;
        try
        {
            int count = NativeMethods.acacia_nav_bake_tiled_count(handle);
            if (count < 0)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"acacia_nav_bake_tiled_count returned {count}"));

            mesh = new TiledNavMesh(tileSize, agentTypeId);
            for (uint i = 0; i < (uint)count; i++)
            {
                int x = 0;
                int z = 0;
                uint byteLen = 0;
                byte ok;
                unsafe
                {
                    ok = NativeMethods.acacia_nav_bake_tiled_get_tile(
                        handle,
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
                            handle,
                            i,
                            (IntPtr)bufPtr,
                            byteLen);
                    }
                }
                if (written < 0 || (uint)written != byteLen)
                    throw new InvalidOperationException(
                        NativeErrors.Describe($"acacia_nav_bake_tiled_copy_bytes failed at index {i} (rc={written})"));

                mesh.LoadTile(buffer);
            }

            // Reaching here transfers ownership of `mesh` to the caller.
            var result = mesh;
            mesh = null;
            return result;
        }
        finally
        {
            NativeMethods.acacia_nav_bake_tiled_destroy(handle);
            mesh?.Dispose();
        }
    }

    /// <summary>
    /// Bake a tile-aware navmesh from a <see cref="NavMeshBuilder"/> that has
    /// already been populated with surfaces / obstacles / area modifiers /
    /// off-mesh links. The resulting tiles are loaded into a fresh
    /// <see cref="TiledNavMesh"/>; the caller takes ownership and is
    /// responsible for disposing it.
    /// </summary>
    /// <param name="builder">Staged bake input. Must not be disposed.</param>
    /// <param name="settings">Bake settings; pass <see cref="DefaultBakeSettings"/> for the spec defaults.</param>
    /// <param name="tileSize">Uniform tile footprint (world units, &gt; 0).</param>
    /// <param name="agentTypeId">Agent type identifier; baked into the tile metadata.</param>
    /// <exception cref="ArgumentNullException">builder is null.</exception>
    /// <exception cref="ArgumentOutOfRangeException">tileSize is not strictly positive.</exception>
    /// <exception cref="InvalidOperationException">The native bake call failed.</exception>
    public static TiledNavMesh BakeTiled(
        NavMeshBuilder builder,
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

        TiledNavMesh? mesh = null;
        try
        {
            int count = NativeMethods.acacia_nav_bake_tiled_count(iterHandle);
            if (count < 0)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"acacia_nav_bake_tiled_count returned {count}"));

            mesh = new TiledNavMesh(tileSize, agentTypeId);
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
    /// Bake settings used by the navmesh pipeline. Matches the defaults in
    /// the Rust <c>NavMeshBakeSettings::default</c> implementation.
    /// </summary>
    public static FfiNavMeshBakeSettings DefaultBakeSettings => new()
    {
        CellSize = 0.3f,
        CellHeight = 0.2f,
        MinRegionArea = 8,
        MergeRegionArea = 20,
        MaxEdgeLength = 12.0f,
        MaxSimplificationError = 1.3f,
        MaxVertsPerPoly = 6,
        DetailSampleDistance = 6.0f,
        DetailSampleMaxError = 1.0f,
        TwoSidedSurfaces = 0,
    };

    private static unsafe NavPath TakePathFromHandle(ulong handle)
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
            if (written == NavPath.TruncatedCode)
            {
                capacity = GrowCapacity(capacity);
                continue;
            }
            if (written < 0)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"NavMesh async path read failed (rc={written})"));
            if (count == 0)
                return NavPath.Empty;

            var waypoints = new Vector3[written];
            for (int i = 0; i < written; i++)
                waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
            NavigationGuards.RequireNonNegative(totalLength, nameof(TakePathFromHandle));
            return new NavPath(
                waypoints,
                NavigationGuards.ReadBoolByte(isComplete, nameof(TakePathFromHandle)),
                totalLength);
        }
        return NavPath.Empty;
    }

    private static Vec3 ToVec3(Vector3 v) => new() { X = v.X, Y = v.Y, Z = v.Z };

    private static NavMeshHit ToNavMeshHit(FfiNavMeshHit hit) =>
        new(
            new Vector3(hit.Position.X, hit.Position.Y, hit.Position.Z),
            new Vector3(hit.Normal.X, hit.Normal.Y, hit.Normal.Z),
            hit.Distance,
            (int)hit.Area);

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
