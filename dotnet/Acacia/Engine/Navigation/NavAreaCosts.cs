#nullable enable

namespace Acacia.Engine.Navigation;

/// <summary>
/// Dimension-neutral navmesh surface for per-agent-type area costs.
/// Dimensional operations live on <c>NavigationWorld3D</c> (XYZ) and
/// <c>NavigationWorld2D</c> (XY).
/// </summary>
public static class NavAreaCosts
{
    /// <summary>Override the traversal cost for the given navmesh area on the given agent type.</summary>
    public static void Set(int agentTypeId, int areaIndex, float cost)
    {
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        uint area = NavigationGuards.RequireAreaIndex(areaIndex, nameof(areaIndex));
        NavigationGuards.RequireAreaCost(cost, nameof(cost));
        ThrowIfFailed(
            NativeMethods.acacia_nav_set_area_cost(agent, area, cost),
            "Area cost write failed");
    }

    /// <summary>Read the current traversal cost for the given navmesh area on the given agent type.</summary>
    public static float Get(int agentTypeId, int areaIndex)
    {
        uint agent = NavigationGuards.RequireAgentTypeId(agentTypeId, nameof(agentTypeId));
        uint area = NavigationGuards.RequireAreaIndex(areaIndex, nameof(areaIndex));
        float cost = NativeMethods.acacia_nav_get_area_cost(agent, area);
        NavigationGuards.RequireAreaCost(cost, nameof(Get));
        return cost;
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
