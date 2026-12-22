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
    public static void Set(NavAgentTypeId agentTypeId, NavAreaId area, float cost)
    {
        byte index = NavigationGuards.RequireArea(area, nameof(area));
        NavigationGuards.RequireAreaCost(cost, nameof(cost));
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_set_area_cost(agentTypeId.Value, index, cost),
            "Area cost write failed"
        );
    }

    /// <summary>Read the current traversal cost for the given navmesh area on the given agent type.</summary>
    public static float Get(NavAgentTypeId agentTypeId, NavAreaId area)
    {
        byte index = NavigationGuards.RequireArea(area, nameof(area));
        float cost = NativeMethods.acacia_nav_get_area_cost(agentTypeId.Value, index);
        NavigationGuards.RequireAreaCost(cost, nameof(Get));
        return cost;
    }
}
