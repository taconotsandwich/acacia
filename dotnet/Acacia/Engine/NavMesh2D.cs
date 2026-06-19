#nullable enable
using System.Numerics;
using System.Threading;
using System.Threading.Tasks;

namespace Acacia.Engine;

/// <summary>2D navigation queries using XY world coordinates.</summary>
public static class NavMesh2D
{
    public static NavPath2D FindPath(Vector2 start, Vector2 goal, int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        return To2D(NavMesh.FindPath(To3D(start), To3D(goal), agentTypeId));
    }

    public static async Task<NavPath2D> FindPathAsync(
        Vector2 start,
        Vector2 goal,
        int agentTypeId = 0,
        CancellationToken cancellationToken = default)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        var path = await NavMesh.FindPathAsync(To3D(start), To3D(goal), agentTypeId, cancellationToken)
            .ConfigureAwait(false);
        return To2D(path);
    }

    public static bool SamplePosition(
        Vector2 worldPos,
        float maxDistance,
        out NavMeshHit2D result,
        int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(worldPos, nameof(worldPos));
        if (NavMesh.SamplePosition(To3D(worldPos), maxDistance, out var hit, agentTypeId))
        {
            result = To2D(hit);
            return true;
        }

        result = default;
        return false;
    }

    public static bool IsReachable(Vector2 start, Vector2 goal, int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(goal, nameof(goal));
        return NavMesh.IsReachable(To3D(start), To3D(goal), agentTypeId);
    }

    public static bool Raycast(Vector2 start, Vector2 end, out NavMeshHit2D hit, int agentTypeId = 0)
    {
        NavigationGuards.RequireFinite(start, nameof(start));
        NavigationGuards.RequireFinite(end, nameof(end));
        if (NavMesh.Raycast(To3D(start), To3D(end), out var hit3D, agentTypeId))
        {
            hit = To2D(hit3D);
            return true;
        }

        hit = default;
        return false;
    }

    public static void SetAreaCost(int areaIndex, float cost) =>
        NavMesh.SetAreaCost(areaIndex, cost);

    public static void SetAreaCost(int agentTypeId, int areaIndex, float cost) =>
        NavMesh.SetAreaCost(agentTypeId, areaIndex, cost);

    public static float GetAreaCost(int areaIndex) => NavMesh.GetAreaCost(areaIndex);

    public static float GetAreaCost(int agentTypeId, int areaIndex) =>
        NavMesh.GetAreaCost(agentTypeId, areaIndex);

    internal static Vector3 To3D(Vector2 value) => new(value.X, 0f, value.Y);

    internal static Vector2 To2D(Vector3 value) => new(value.X, value.Z);

    internal static NavPath2D To2D(NavPath path)
    {
        if (path.IsEmpty)
            return NavPath2D.Empty;

        var source = path.Waypoints;
        var waypoints = new Vector2[source.Length];
        for (int i = 0; i < source.Length; i++)
            waypoints[i] = To2D(source[i]);
        return new NavPath2D(waypoints, path.IsComplete, path.TotalLength);
    }

    private static NavMeshHit2D To2D(NavMeshHit hit) =>
        new(To2D(hit.Position), To2D(hit.Normal), hit.Distance, hit.Area);
}
