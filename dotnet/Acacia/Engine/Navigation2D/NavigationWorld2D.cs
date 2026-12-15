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
    public static int[] LoadedAgentTypes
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
                            NativeMethods.acacia_nav2d_loaded_agent_types(
                                (IntPtr)ptr,
                                capacity,
                                (IntPtr)(&required)),
                            "acacia_nav2d_loaded_agent_types failed");
                    }
                    if (required > capacity)
                    {
                        capacity = required;
                        continue;
                    }
                    var result = new int[required];
                    for (int i = 0; i < result.Length; i++)
                        result[i] = (int)buffer[i];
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
    public static NavMeshStats2D? NavMeshStats(int agentTypeId)
    {
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        unsafe
        {
            FfiNavMeshStats2D stats = default;
            byte ok = NativeMethods.acacia_nav2d_get_stats(agent, (IntPtr)(&stats));
            if (!NavigationGuards.ReadBoolByte(ok, nameof(NavMeshStats)))
                return null;
            return new NavMeshStats2D(
                stats.EstimatedBytes,
                stats.VertexCount,
                stats.PolygonCount,
                new Vector2(stats.BoundsMin.X, stats.BoundsMin.Y),
                new Vector2(stats.BoundsMax.X, stats.BoundsMax.Y));
        }
    }

    public static void BakeScene(int agentTypeId = 0)
    {
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav2d_bake_scene(agent),
            "NavigationWorld2D.BakeScene failed");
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
        Vec2 ffiStart = ToVec2(start);
        Vec2 ffiGoal = ToVec2(goal);
        return NavigationGuards.ReadPath<Vec2, NavPath2D>(
            (ptr, cap, count, complete, totalLen) => NativeMethods.acacia_nav2d_find_path(
                ffiStart,
                ffiGoal,
                agent,
                ptr,
                cap,
                count,
                complete,
                totalLen),
            NavPath2D.Empty,
            ToPath2D,
            "NavigationWorld2D.FindPath failed",
            nameof(FindPath));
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
        return NavigationGuards.FindPathAsync(
            handle,
            static h => NativeMethods.acacia_nav2d_path_handle_is_complete(h),
            TakePathFromHandle,
            static h => NativeMethods.acacia_nav2d_path_handle_destroy(h),
            cancellationToken);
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

    private static NavPath2D TakePathFromHandle(ulong handle) =>
        NavigationGuards.ReadPath<Vec2, NavPath2D>(
            (ptr, cap, count, complete, totalLen) => NativeMethods.acacia_nav2d_path_handle_try_take(
                handle,
                ptr,
                cap,
                count,
                complete,
                totalLen),
            NavPath2D.Empty,
            ToPath2D,
            "NavigationWorld2D async path read failed",
            nameof(TakePathFromHandle));

    internal static NavPath2D ToPath2D(Vec2[] buffer, int written, bool isComplete, float totalLength)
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
