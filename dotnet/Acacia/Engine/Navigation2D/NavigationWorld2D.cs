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
    /// <summary>
    /// The agent type ids whose 2D navmesh is currently loaded, ascending.
    /// Returns an empty array when no navmesh is loaded.
    /// </summary>
    public static NavAgentTypeId[] LoadedAgentTypes
    {
        get
        {
            unsafe
            {
                uint capacity = 8;
                while (true)
                {
                    var buffer = new uint[capacity];
                    uint required;
                    fixed (uint* ptr = buffer)
                    {
                        NavigationGuards.ThrowIfFailed(
                            NativeMethods.acacia_nav2d_loaded_agent_types((IntPtr)ptr, capacity, (IntPtr)(&required)),
                            "acacia_nav2d_loaded_agent_types failed"
                        );
                    }
                    if (required > capacity)
                    {
                        capacity = required;
                        continue;
                    }
                    var result = new NavAgentTypeId[required];
                    for (int i = 0; i < result.Length; i++)
                        result[i] = new NavAgentTypeId(buffer[i]);
                    return result;
                }
            }
        }
    }

    /// <summary>
    /// Read the navmesh statistics for the 2D navmesh loaded for
    /// <paramref name="agentTypeId"/>. Returns <c>null</c> when no navmesh is
    /// loaded for that agent type.
    /// </summary>
    internal static NavMeshStats2D? NavMeshStats(NavAgentTypeId agentTypeId)
    {
        unsafe
        {
            FfiNavMeshStats2D stats = default;
            byte ok = NativeMethods.acacia_nav2d_get_stats(agentTypeId.Value, (IntPtr)(&stats));
            if (!NavigationGuards.ReadBoolByte(ok, nameof(NavMeshStats)))
                return null;
            return new NavMeshStats2D(
                stats.EstimatedBytes,
                stats.VertexCount,
                stats.PolygonCount,
                new Vector2(stats.BoundsMin.X, stats.BoundsMin.Y),
                new Vector2(stats.BoundsMax.X, stats.BoundsMax.Y)
            );
        }
    }

    public static void BakeScene(NavAgentTypeId agentTypeId = default)
    {
        BakeException2D.ThrowIfFailed(
            NativeMethods.acacia_nav2d_bake_scene(agentTypeId.Value),
            "NavigationWorld2D.BakeScene failed"
        );
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/>. Returns <see cref="NavPath2D.Empty"/> when no
    /// path exists.
    /// </summary>
    public static NavPath2D FindPath(Vector2 start, Vector2 goal, NavAgentTypeId agentTypeId = default)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        Vec2 ffiStart = NavigationGuards.ToVec2(start);
        Vec2 ffiGoal = NavigationGuards.ToVec2(goal);
        return NavigationGuards.ReadPath<Vec2, NavPath2D>(
            (ptr, cap, count, complete, totalLen) =>
                NativeMethods.acacia_nav2d_find_path(
                    ffiStart,
                    ffiGoal,
                    agentTypeId.Value,
                    ptr,
                    cap,
                    count,
                    complete,
                    totalLen
                ),
            NavPath2D.Empty,
            ToPath2D,
            "NavigationWorld2D.FindPath failed",
            nameof(FindPath)
        );
    }

    /// <summary>
    /// Asynchronously compute a path. The returned <see cref="Task{TResult}"/>
    /// resolves on the engine main loop once the background pathfind completes.
    /// </summary>
    public static Task<NavPath2D> FindPathAsync(
        Vector2 start,
        Vector2 goal,
        NavAgentTypeId agentTypeId = default,
        CancellationToken cancellationToken = default
    )
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        ulong handle = NativeMethods.acacia_nav2d_find_path_async(
            NavigationGuards.ToVec2(start),
            NavigationGuards.ToVec2(goal),
            agentTypeId.Value
        );
        return NavigationGuards.FindPathAsync(
            handle,
            static h => NativeMethods.acacia_nav2d_path_handle_is_complete(h),
            TakePathFromHandle,
            static h => NativeMethods.acacia_nav2d_path_handle_destroy(h),
            cancellationToken
        );
    }

    /// <summary>
    /// Find the nearest point on the navmesh within <paramref name="maxDistance"/>
    /// of <paramref name="worldPos"/>. Returns false when no point is within range.
    /// </summary>
    public static bool SamplePosition(
        Vector2 worldPos,
        float maxDistance,
        out NavMeshHit2D result,
        NavAgentTypeId agentTypeId = default
    )
    {
        NavigationGuards.RequireFinite(worldPos, nameof(worldPos));
        NavigationGuards.RequireNonNegative(maxDistance, nameof(maxDistance));
        unsafe
        {
            FfiNavMeshHit2D ffiHit = default;
            byte ok = NativeMethods.acacia_nav2d_sample_position(
                NavigationGuards.ToVec2(worldPos),
                maxDistance,
                agentTypeId.Value,
                (IntPtr)(&ffiHit)
            );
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
    public static bool IsReachable(Vector2 start, Vector2 goal, NavAgentTypeId agentTypeId = default)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav2d_is_reachable(
                NavigationGuards.ToVec2(start),
                NavigationGuards.ToVec2(goal),
                agentTypeId.Value
            ),
            nameof(NativeMethods.acacia_nav2d_is_reachable)
        );
    }

    /// <summary>
    /// Trace a ray across the navmesh surface. Returns false when the whole way to <paramref name="end"/> is
    /// walkable. Returns true, with the point, the distance and the reason in <paramref name="hit"/>, when the
    /// ray reached an edge, when <paramref name="start"/> is off the navmesh, or when the agent type has no
    /// navmesh.
    /// </summary>
    public static bool Raycast(
        Vector2 start,
        Vector2 end,
        out NavRaycastHit2D hit,
        NavAgentTypeId agentTypeId = default
    )
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(end, nameof(end));
        unsafe
        {
            FfiNavRaycastHit2D ffiHit = default;
            byte didHit = NativeMethods.acacia_nav2d_raycast(
                NavigationGuards.ToVec2(start),
                NavigationGuards.ToVec2(end),
                agentTypeId.Value,
                (IntPtr)(&ffiHit)
            );
            if (!NavigationGuards.ReadBoolByte(didHit, nameof(NativeMethods.acacia_nav2d_raycast)))
            {
                hit = default;
                return false;
            }
            hit = new NavRaycastHit2D(
                NavigationGuards.ToVector2(ffiHit.Point),
                NavigationGuards.ToVector2(ffiHit.Normal),
                ffiHit.Distance,
                (NavRaycastReason)ffiHit.Reason
            );
            return true;
        }
    }

    private static NavPath2D TakePathFromHandle(ulong handle) =>
        NavigationGuards.ReadPath<Vec2, NavPath2D>(
            (ptr, cap, count, complete, totalLen) =>
                NativeMethods.acacia_nav2d_path_handle_try_take(handle, ptr, cap, count, complete, totalLen),
            NavPath2D.Empty,
            ToPath2D,
            "NavigationWorld2D async path read failed",
            nameof(TakePathFromHandle)
        );

    internal static NavPath2D ToPath2D(Vec2[] buffer, int written, bool isComplete, float totalLength)
    {
        var waypoints = new Vector2[written];
        for (int i = 0; i < written; i++)
            waypoints[i] = new Vector2(buffer[i].X, buffer[i].Y);
        return new NavPath2D(waypoints, isComplete, totalLength);
    }

    private static NavMeshHit2D ToNavMeshHit2D(FfiNavMeshHit2D hit) =>
        new(
            new Vector2(hit.Position.X, hit.Position.Y),
            new Vector2(hit.Normal.X, hit.Normal.Y),
            hit.Distance,
            checked((int)hit.PolygonIndex),
            NavigationGuards.ReadArea(hit.Area, nameof(ToNavMeshHit2D))
        );
}
