#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>
/// 2D navigation queries against the loaded navmeshes, using XY world
/// coordinates. Use a <c>NavMeshAgent2D</c> on a node for path-following;
/// this class is for one-off queries. Area costs live on
/// <see cref="NavAreaCosts"/>.
/// </summary>
public static class NavigationWorld2D
{
    public static void BakeScene(int agentTypeId = 0)
    {
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        StatusCode status = NativeMethods.acacia_nav2d_bake_scene(agent);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("NavigationWorld2D.BakeScene failed", status));
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/>. Returns <see cref="NavPath2D.Empty"/> when no
    /// path exists.
    /// </summary>
    public static NavPath2D FindPath(Vector2 start, Vector2 goal, int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        unsafe
        {
            var ffiStart = ToVec2(start);
            var ffiGoal = ToVec2(goal);

            uint capacity = 64;
            while (capacity > 0)
            {
                var buffer = new Vec2[capacity];
                uint count = 0;
                byte isComplete = 0;
                float totalLength = 0f;
                int written;
                fixed (Vec2* ptr = buffer)
                {
                    written = NativeMethods.acacia_nav2d_find_path(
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
                        NativeErrors.Describe($"NavigationWorld2D.FindPath failed (rc={written})"));
                if (count == 0)
                    return NavPath2D.Empty;

                NavigationGuards.RequireNonNegative(totalLength, nameof(FindPath));
                return ToPath2D(
                    buffer,
                    written,
                    NavigationGuards.ReadBoolByte(isComplete, nameof(FindPath)),
                    totalLength);
            }
            return NavPath2D.Empty;
        }
    }

    /// <summary>
    /// Asynchronously compute a path. The returned <see cref="Task{TResult}"/>
    /// resolves on the engine main loop once the background pathfind completes.
    /// </summary>
    public static Task<NavPath2D> FindPathAsync(
        Vector2 start,
        Vector2 goal,
        int agentTypeId = 0,
        CancellationToken cancellationToken = default)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        ulong handle = NativeMethods.acacia_nav2d_find_path_async(
            ToVec2(start),
            ToVec2(goal),
            agent);
        if (handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Asynchronous nav path request failed"));

        var tcs = new TaskCompletionSource<NavPath2D>(TaskCreationOptions.RunContinuationsAsynchronously);

        var pending = new PendingContinuation(
            predicate: () =>
            {
                if (cancellationToken.IsCancellationRequested)
                {
                    NativeMethods.acacia_nav2d_path_handle_destroy(handle);
                    tcs.TrySetCanceled(cancellationToken);
                    return true;
                }
                return NavigationGuards.ReadBoolByte(
                    NativeMethods.acacia_nav2d_path_handle_is_complete(handle),
                    nameof(NativeMethods.acacia_nav2d_path_handle_is_complete));
            },
            entityBits: 0,
            ct: cancellationToken);
        pending.Register(() =>
        {
            if (tcs.Task.IsCompleted)
                return;
            NavPath2D path = TakePathFromHandle(handle);
            NativeMethods.acacia_nav2d_path_handle_destroy(handle);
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
        Vector2 worldPos,
        float maxDistance,
        out NavMeshHit2D result,
        int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(worldPos, nameof(worldPos));
        NavigationGuards.RequireNonNegative(maxDistance, nameof(maxDistance));
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        unsafe
        {
            FfiNavMeshHit2D ffiHit = default;
            byte ok = NativeMethods.acacia_nav2d_sample_position(
                ToVec2(worldPos),
                maxDistance,
                agent,
                (IntPtr)(&ffiHit));
            if (!NavigationGuards.ReadBoolByte(ok, nameof(NativeMethods.acacia_nav2d_sample_position)))
            {
                result = default;
                return false;
            }
            result = ToNavMeshHit2D(ffiHit);
            return true;
        }
    }

    /// <summary>
    /// Whether <paramref name="goal"/> is reachable from <paramref name="start"/>
    /// for the given agent type.
    /// </summary>
    public static bool IsReachable(Vector2 start, Vector2 goal, int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav2d_is_reachable(
                ToVec2(start),
                ToVec2(goal),
                agent),
            nameof(NativeMethods.acacia_nav2d_is_reachable));
    }

    /// <summary>
    /// Trace a ray across the navmesh surface. Returns true if the ray hit a
    /// boundary edge (left the mesh) and writes the exit point into
    /// <paramref name="hit"/>.
    /// </summary>
    public static bool Raycast(Vector2 start, Vector2 end, out NavMeshHit2D hit, int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(end, nameof(end));
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        unsafe
        {
            FfiNavMeshHit2D ffiHit = default;
            byte didHit = NativeMethods.acacia_nav2d_raycast(
                ToVec2(start),
                ToVec2(end),
                agent,
                (IntPtr)(&ffiHit));
            if (!NavigationGuards.ReadBoolByte(didHit, nameof(NativeMethods.acacia_nav2d_raycast)))
            {
                hit = default;
                return false;
            }
            hit = ToNavMeshHit2D(ffiHit);
            return true;
        }
    }

    private static uint GrowCapacity(uint capacity)
    {
        if (capacity > uint.MaxValue / 2)
            throw new InvalidOperationException("Nav path capacity exceeded uint range.");
        return capacity * 2;
    }

    private static unsafe NavPath2D TakePathFromHandle(ulong handle)
    {
        uint capacity = 64;
        while (capacity > 0)
        {
            var buffer = new Vec2[capacity];
            uint count = 0;
            byte isComplete = 0;
            float totalLength = 0f;
            int written;
            fixed (Vec2* ptr = buffer)
            {
                written = NativeMethods.acacia_nav2d_path_handle_try_take(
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
                    NativeErrors.Describe($"NavigationWorld2D async path read failed (rc={written})"));
            if (count == 0)
                return NavPath2D.Empty;

            NavigationGuards.RequireNonNegative(totalLength, nameof(TakePathFromHandle));
            return ToPath2D(
                buffer,
                written,
                NavigationGuards.ReadBoolByte(isComplete, nameof(TakePathFromHandle)),
                totalLength);
        }
        return NavPath2D.Empty;
    }

    private static NavPath2D ToPath2D(Vec2[] buffer, int written, bool isComplete, float totalLength)
    {
        var waypoints = new Vector2[written];
        for (int i = 0; i < written; i++)
            waypoints[i] = new Vector2(buffer[i].X, buffer[i].Y);
        return new NavPath2D(waypoints, isComplete, totalLength);
    }

    private static Vec2 ToVec2(Vector2 value) => new() { X = value.X, Y = value.Y };

    private static NavMeshHit2D ToNavMeshHit2D(FfiNavMeshHit2D hit) =>
        new(
            new Vector2(hit.Position.X, hit.Position.Y),
            new Vector2(hit.Normal.X, hit.Normal.Y),
            hit.Distance,
            hit.PolygonIndex,
            (int)hit.Area);
}
