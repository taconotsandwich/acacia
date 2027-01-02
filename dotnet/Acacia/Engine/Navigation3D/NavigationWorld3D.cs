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
                            NativeMethods.acacia_nav3d_loaded_agent_types((IntPtr)ptr, capacity, (IntPtr)(&required)),
                            "acacia_nav3d_loaded_agent_types failed"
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
    /// Read the navmesh statistics for the navmesh loaded for
    /// <paramref name="agentTypeId"/>. Returns <c>null</c> when no navmesh is
    /// loaded for that agent type.
    /// </summary>
    internal static NavMeshStats3D? NavMeshStats(NavAgentTypeId agentTypeId)
    {
        unsafe
        {
            FfiNavMeshStats3D stats = default;
            byte ok = NativeMethods.acacia_nav3d_get_stats(agentTypeId.Value, (IntPtr)(&stats));
            if (!NavigationGuards.ReadBoolByte(ok, nameof(NavMeshStats)))
                return null;
            return new NavMeshStats3D(
                stats.EstimatedBytes,
                stats.VertexCount,
                stats.PolygonCount,
                stats.OffMeshLinkCount,
                new Vector3(stats.BoundsMin.X, stats.BoundsMin.Y, stats.BoundsMin.Z),
                new Vector3(stats.BoundsMax.X, stats.BoundsMax.Y, stats.BoundsMax.Z)
            );
        }
    }

    /// <summary>
    /// Register <paramref name="mesh"/> with the world's navigation resource
    /// for <paramref name="agentTypeId"/>. Tile loads and unloads become
    /// visible to ECS agents on the next system tick. Returns the tiled
    /// navmesh this one replaces, which the caller disposes, or <c>null</c>.
    /// </summary>
    public static TiledNavMesh? RegisterTiledNavMesh(NavAgentTypeId agentTypeId, TiledNavMesh mesh)
    {
        ArgumentNullException.ThrowIfNull(mesh);
        ulong replaced = 0;
        unsafe
        {
            NavigationGuards.ReadBoolByte(
                NativeMethods.acacia_nav3d_world_register_tiled(agentTypeId.Value, mesh.Handle, (IntPtr)(&replaced)),
                nameof(RegisterTiledNavMesh)
            );
        }
        return replaced == 0 ? null : new TiledNavMesh(replaced);
    }

    /// <summary>
    /// Unregister the tiled navmesh for <paramref name="agentTypeId"/>. Returns
    /// <c>true</c> when an entry was removed.
    /// </summary>
    public static bool UnregisterTiledNavMesh(NavAgentTypeId agentTypeId)
    {
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav3d_world_unregister_tiled(agentTypeId.Value),
            nameof(UnregisterTiledNavMesh)
        );
    }

    /// <summary>
    /// Synchronously compute a path from <paramref name="start"/> to
    /// <paramref name="goal"/>. Returns <see cref="NavPath3D.Empty"/> when no
    /// path exists.
    /// </summary>
    public static NavPath3D FindPath(Vector3 start, Vector3 goal, NavAgentTypeId agentTypeId = default)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        Vec3 ffiStart = NavigationGuards.ToVec3(start);
        Vec3 ffiGoal = NavigationGuards.ToVec3(goal);
        return NavigationGuards.ReadPath<Vec3, NavPath3D>(
            (ptr, cap, count, complete, totalLen) =>
                NativeMethods.acacia_nav3d_find_path(
                    ffiStart,
                    ffiGoal,
                    agentTypeId.Value,
                    ptr,
                    cap,
                    count,
                    complete,
                    totalLen
                ),
            NavPath3D.Empty,
            ToPath3D,
            "NavigationWorld3D.FindPath failed",
            nameof(FindPath)
        );
    }

    /// <summary>
    /// Asynchronously compute a path. The returned <see cref="Task{TResult}"/>
    /// resolves on the engine main loop once the background pathfind completes.
    /// </summary>
    public static Task<NavPath3D> FindPathAsync(
        Vector3 start,
        Vector3 goal,
        NavAgentTypeId agentTypeId = default,
        CancellationToken cancellationToken = default
    )
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        ulong handle = NativeMethods.acacia_nav3d_find_path_async(
            NavigationGuards.ToVec3(start),
            NavigationGuards.ToVec3(goal),
            agentTypeId.Value
        );
        return NavigationGuards.FindPathAsync(
            handle,
            static h => NativeMethods.acacia_nav3d_path_handle_is_complete(h),
            TakePathFromHandle,
            static h => NativeMethods.acacia_nav3d_path_handle_destroy(h),
            cancellationToken
        );
    }

    /// <summary>
    /// Find the nearest point on the navmesh within <paramref name="maxDistance"/>
    /// of <paramref name="worldPos"/>. Returns false when no point is within range.
    /// </summary>
    public static bool SamplePosition(
        Vector3 worldPos,
        float maxDistance,
        out NavMeshHit3D result,
        NavAgentTypeId agentTypeId = default
    )
    {
        NavigationGuards.RequireFinite(worldPos, nameof(worldPos));
        NavigationGuards.RequireNonNegative(maxDistance, nameof(maxDistance));
        unsafe
        {
            FfiNavMeshHit3D ffiHit = default;
            byte ok = NativeMethods.acacia_nav3d_sample_position(
                NavigationGuards.ToVec3(worldPos),
                maxDistance,
                agentTypeId.Value,
                (IntPtr)(&ffiHit)
            );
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
    public static bool IsReachable(Vector3 start, Vector3 goal, NavAgentTypeId agentTypeId = default)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        return NavigationGuards.ReadBoolByte(
            NativeMethods.acacia_nav3d_is_reachable(
                NavigationGuards.ToVec3(start),
                NavigationGuards.ToVec3(goal),
                agentTypeId.Value
            ),
            nameof(NativeMethods.acacia_nav3d_is_reachable)
        );
    }

    /// <summary>
    /// Trace a ray across the navmesh surface. Returns false when the whole way to <paramref name="end"/> is
    /// walkable. Returns true, with the point, the distance and the reason in <paramref name="hit"/>, when the
    /// ray reached an edge, when <paramref name="start"/> is off the navmesh, or when the agent type has no
    /// navmesh.
    /// </summary>
    public static bool Raycast(
        Vector3 start,
        Vector3 end,
        out NavRaycastHit3D hit,
        NavAgentTypeId agentTypeId = default
    )
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(end, nameof(end));
        unsafe
        {
            FfiNavRaycastHit3D ffiHit = default;
            byte didHit = NativeMethods.acacia_nav3d_raycast(
                NavigationGuards.ToVec3(start),
                NavigationGuards.ToVec3(end),
                agentTypeId.Value,
                (IntPtr)(&ffiHit)
            );
            if (!NavigationGuards.ReadBoolByte(didHit, nameof(NativeMethods.acacia_nav3d_raycast)))
            {
                hit = default;
                return false;
            }
            hit = new NavRaycastHit3D(
                NavigationGuards.ToVector3(ffiHit.Point),
                NavigationGuards.ToVector3(ffiHit.Normal),
                ffiHit.Distance,
                (NavRaycastReason)ffiHit.Reason
            );
            return true;
        }
    }

    private static NavPath3D TakePathFromHandle(ulong handle) =>
        NavigationGuards.ReadPath<Vec3, NavPath3D>(
            (ptr, cap, count, complete, totalLen) =>
                NativeMethods.acacia_nav3d_path_handle_try_take(handle, ptr, cap, count, complete, totalLen),
            NavPath3D.Empty,
            ToPath3D,
            "NavigationWorld3D async path read failed",
            nameof(TakePathFromHandle)
        );

    internal static NavPath3D ToPath3D(Vec3[] buffer, int written, bool isComplete, float totalLength)
    {
        var waypoints = new Vector3[written];
        for (int i = 0; i < written; i++)
            waypoints[i] = new Vector3(buffer[i].X, buffer[i].Y, buffer[i].Z);
        return new NavPath3D(waypoints, isComplete, totalLength);
    }

    private static NavMeshHit3D ToNavMeshHit(FfiNavMeshHit3D hit) =>
        new(
            new Vector3(hit.Position.X, hit.Position.Y, hit.Position.Z),
            new Vector3(hit.Normal.X, hit.Normal.Y, hit.Normal.Z),
            hit.Distance,
            checked((int)hit.PolygonIndex),
            NavigationGuards.ReadArea(hit.Area, nameof(ToNavMeshHit))
        );
}
