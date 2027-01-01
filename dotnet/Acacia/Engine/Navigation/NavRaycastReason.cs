namespace Acacia.Engine.Navigation;

/// <summary>Why a navmesh raycast ended before its end point.</summary>
public enum NavRaycastReason : byte
{
    /// <summary>The ray reached an edge of the navmesh.</summary>
    Edge = 0,

    /// <summary>The start point is not on or near the navmesh.</summary>
    StartOffMesh = 1,

    /// <summary>The agent type has no navmesh loaded.</summary>
    NoNavMesh = 2,
}
