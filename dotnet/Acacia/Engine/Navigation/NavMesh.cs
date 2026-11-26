#nullable enable

namespace Acacia.Engine.Navigation;

/// <summary>
/// Dimension-neutral navmesh surface for per-agent-type area costs.
/// Dimensional operations live on <c>NavMesh3D</c> (XYZ) and
/// <c>NavMesh2D</c> (XY).
/// </summary>
public static class NavMesh
{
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
    /// Bake settings used by the navmesh pipeline. Matches the defaults in
    /// the Rust <c>NavMeshBakeSettings::default</c> implementation.
    /// </summary>
    public static FfiNavMeshBakeSettings3D DefaultBakeSettings => new()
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

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
