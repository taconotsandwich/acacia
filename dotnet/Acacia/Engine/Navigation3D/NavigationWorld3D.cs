#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// 3D navigation queries against the loaded navmeshes, using XYZ world
/// coordinates. Mirrors the query surface of <c>UnityEngine.AI.NavMesh</c>.
/// Use a <c>NavMeshAgent3D</c> on a node for path-following; this class is
/// for one-off queries. Area costs live on <see cref="NavAreaCosts"/>.
/// </summary>
public static class NavigationWorld3D
{
    /// <summary>
    /// The agent type ids whose navmesh is currently loaded. Returns an empty
    /// array when no navmesh is loaded.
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
                            NativeMethods.acacia_nav3d_loaded_agent_types(
                                (IntPtr)ptr,
                                capacity,
                                (IntPtr)(&required)),
                            "acacia_nav3d_loaded_agent_types failed");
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
    /// Read the navmesh statistics for the navmesh loaded for
    /// <paramref name="agentTypeId"/>. Returns <c>null</c> when no navmesh is
    /// loaded for that agent type.
    /// </summary>
    public static NavMeshStats3D? NavMeshStats(int agentTypeId)
    {
        unsafe
        {
            FfiNavMeshStats3D stats = default;
            byte ok = NativeMethods.acacia_nav3d_get_stats(
                (uint)agentTypeId,
                (IntPtr)(&stats));
            if (!NavigationGuards.ReadBoolByte(ok, nameof(NavMeshStats)))
                return null;
            return new NavMeshStats3D(
                stats.EstimatedBytes,
                stats.VertexCount,
                stats.PolygonCount,
                stats.OffMeshLinkCount,
                new Vector3(stats.BoundsMin.X, stats.BoundsMin.Y, stats.BoundsMin.Z),
                new Vector3(stats.BoundsMax.X, stats.BoundsMax.Y, stats.BoundsMax.Z));
        }
    }

    /// <summary>
    /// Register <paramref name="mesh"/> with the world's navigation resource
    /// for <paramref name="agentTypeId"/>. Tile loads and unloads become
    /// visible to ECS agents on the next system tick.
    /// </summary>
    public static bool RegisterTiledNavMesh(uint agentTypeId, TiledNavMesh mesh)
    {
        ArgumentNullException.ThrowIfNull(mesh);
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav3d_world_register_tiled(agentTypeId, mesh.Handle),
            nameof(RegisterTiledNavMesh));
    }

    /// <summary>
    /// Unregister the tiled navmesh for <paramref name="agentTypeId"/>. Returns
    /// <c>true</c> when an entry was removed.
    /// </summary>
    public static bool UnregisterTiledNavMesh(uint agentTypeId)
    {
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav3d_world_unregister_tiled(agentTypeId),
            nameof(UnregisterTiledNavMesh));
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
        Vec3 ffiStart = ToVec3(start);
        Vec3 ffiGoal = ToVec3(goal);
        return NavigationGuards.ReadPath<Vec3, NavPath3D>(
            (ptr, cap, count, complete, totalLen) => NativeMethods.acacia_nav3d_find_path(
                ffiStart,
                ffiGoal,
                agent,
                ptr,
                cap,
                count,
                complete,
                totalLen),
            NavPath3D.Empty,
            ToPath3D,
            "NavigationWorld3D.FindPath failed",
            nameof(FindPath));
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
        ulong handle = NativeMethods.acacia_nav3d_find_path_async(
            ToVec3(start),
            ToVec3(goal),
            agent);
        return NavigationGuards.FindPathAsync(
            handle,
            static h => NativeMethods.acacia_nav3d_path_handle_is_complete(h),
            TakePathFromHandle,
            static h => NativeMethods.acacia_nav3d_path_handle_destroy(h),
            cancellationToken);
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
            FfiNavMeshHit3D ffiHit = default;
            byte ok = NativeMethods.acacia_nav3d_sample_position(
                ToVec3(worldPos),
                maxDistance,
                agent,
                (IntPtr)(&ffiHit));
            if (!NavigationGuards.ReadBoolByte(ok, nameof(NativeMethods.acacia_nav3d_sample_position)))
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
            NativeMethods.acacia_nav3d_is_reachable(
                ToVec3(start),
                ToVec3(goal),
                agent),
            nameof(NativeMethods.acacia_nav3d_is_reachable));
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
            FfiNavMeshHit3D ffiHit = default;
            byte didHit = NativeMethods.acacia_nav3d_raycast(
                ToVec3(start),
                ToVec3(end),
                agent,
                (IntPtr)(&ffiHit));
            if (!NavigationGuards.ReadBoolByte(didHit, nameof(NativeMethods.acacia_nav3d_raycast)))
            {
                hit = default;
                return false;
            }
            hit = ToNavMeshHit(ffiHit);
            return true;
        }
    }

    private static NavPath3D TakePathFromHandle(ulong handle) =>
        NavigationGuards.ReadPath<Vec3, NavPath3D>(
            (ptr, cap, count, complete, totalLen) => NativeMethods.acacia_nav3d_path_handle_try_take(
                handle,
                ptr,
                cap,
                count,
                complete,
                totalLen),
            NavPath3D.Empty,
            ToPath3D,
            "NavigationWorld3D async path read failed",
            nameof(TakePathFromHandle));

    internal static NavPath3D ToPath3D(Vec3[] buffer, int written, bool isComplete, float totalLength)
    {
        var waypoints = new Vector3[written];
        for (int i = 0; i < written; i++)
            waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
        return new NavPath3D(waypoints, isComplete, totalLength);
    }

    private static Vec3 ToVec3(Vector3 v) => new() { X = v.X, Y = v.Y, Z = v.Z };

    private static NavMeshHit3D ToNavMeshHit(FfiNavMeshHit3D hit) =>
        new(
            new Vector3(hit.Position.X, hit.Position.Y, hit.Position.Z),
            new Vector3(hit.Normal.X, hit.Normal.Y, hit.Normal.Z),
            hit.Distance,
            hit.PolygonIndex,
            (int)hit.Area);
}
