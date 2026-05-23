#nullable enable
using System.Numerics;
using System.Threading;
using System.Threading.Tasks;

namespace Acacia.Engine;

/// <summary>
/// Provides static navigation queries against the loaded navmeshes. Mirrors
/// <c>UnityEngine.AI.NavMesh</c>. Use a <see cref="NavMeshAgent"/> on a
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
                        (uint)agentTypeId,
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
                    return NavPath.Empty;
                if (count == 0)
                    return NavPath.Empty;

                var waypoints = new Vector3[written];
                for (int i = 0; i < written; i++)
                    waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
                return new NavPath(waypoints, isComplete != 0, totalLength);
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
        ulong handle = NativeMethods.acacia_nav_find_path_async(
            ToVec3(start),
            ToVec3(goal),
            (uint)agentTypeId);
        if (handle == 0)
            return Task.FromResult(NavPath.Empty);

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
                return NativeMethods.acacia_nav_path_handle_is_complete(handle) != 0;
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
        unsafe
        {
            FfiNavMeshHit ffiHit = default;
            byte ok = NativeMethods.acacia_nav_sample_position(
                ToVec3(worldPos),
                maxDistance,
                (uint)agentTypeId,
                (IntPtr)(&ffiHit));
            if (ok == 0)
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
        return NativeMethods.acacia_nav_is_reachable(
            ToVec3(start),
            ToVec3(goal),
            (uint)agentTypeId) != 0;
    }

    /// <summary>
    /// Trace a ray across the navmesh surface. Returns true if the ray hit a
    /// boundary edge (left the mesh) and writes the exit point into
    /// <paramref name="hit"/>.
    /// </summary>
    public static bool Raycast(Vector3 start, Vector3 end, out NavMeshHit hit, int agentTypeId = 0)
    {
        unsafe
        {
            FfiNavMeshHit ffiHit = default;
            byte didHit = NativeMethods.acacia_nav_raycast(
                ToVec3(start),
                ToVec3(end),
                (uint)agentTypeId,
                (IntPtr)(&ffiHit));
            if (didHit == 0)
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
        if (areaIndex < 0)
            return;
        NativeMethods.acacia_nav_set_area_cost((uint)agentTypeId, (uint)areaIndex, cost);
    }

    /// <summary>Read the current traversal cost for the given navmesh area on agent type 0.</summary>
    public static float GetAreaCost(int areaIndex) => GetAreaCost(0, areaIndex);

    /// <summary>Read the current traversal cost for the given navmesh area on the given agent type.</summary>
    public static float GetAreaCost(int agentTypeId, int areaIndex)
    {
        if (areaIndex < 0)
            return 0f;
        return NativeMethods.acacia_nav_get_area_cost((uint)agentTypeId, (uint)areaIndex);
    }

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
                return NavPath.Empty;
            if (count == 0)
                return NavPath.Empty;

            var waypoints = new Vector3[written];
            for (int i = 0; i < written; i++)
                waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
            return new NavPath(waypoints, isComplete != 0, totalLength);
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
}
