namespace Acacia.Engine.Navigation;

/// <summary>Why the engine refused a call on a navmesh agent.</summary>
public enum NavAgentError : byte
{
    /// <summary>The speed is NaN, infinite or negative.</summary>
    InvalidSpeed = 0,

    /// <summary>The angular speed is NaN, infinite or negative.</summary>
    InvalidAngularSpeed = 1,

    /// <summary>The acceleration is NaN, infinite or negative.</summary>
    InvalidAcceleration = 2,

    /// <summary>The stopping distance is NaN, infinite or negative.</summary>
    InvalidStoppingDistance = 3,

    /// <summary>The radius is NaN, infinite or negative.</summary>
    InvalidRadius = 4,

    /// <summary>The avoidance priority is above 99.</summary>
    InvalidAvoidancePriority = 5,

    /// <summary>A point or offset has a component that is NaN or infinite.</summary>
    NotFinite = 6,

    /// <summary>The node is dead or has no navmesh agent.</summary>
    MissingAgent = 7,

    /// <summary>The world is drawing the node, so no call can move it now.</summary>
    WorldInUse = 8,
}
