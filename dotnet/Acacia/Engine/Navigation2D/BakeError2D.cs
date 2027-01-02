#nullable enable

namespace Acacia.Engine.Navigation2D;

/// <summary>Why a 2D navmesh bake failed.</summary>
public enum BakeError2D : byte
{
    /// <summary>The scene or builder holds no walkable area.</summary>
    NoWalkableArea = 0,

    /// <summary>A polygon is not convex and counter-clockwise, repeats a vertex or has a bad area.</summary>
    InvalidPolygon = 1,

    /// <summary>A bake setting is out of range.</summary>
    InvalidSettings = 2,

    /// <summary>The agent type is not configured.</summary>
    UnknownAgentType = 3,
}
