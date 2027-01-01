namespace Acacia.Engine.Navigation;

/// <summary>Why the engine refused a call on a navmesh obstacle.</summary>
public enum NavObstacleError : byte
{
    /// <summary>A dimension of the shape is NaN, infinite or not positive.</summary>
    InvalidShape = 0,

    /// <summary>The carve move threshold is NaN, infinite or negative.</summary>
    InvalidCarveMoveThreshold = 1,

    /// <summary>The node is dead or has no navmesh obstacle.</summary>
    MissingObstacle = 2,
}
