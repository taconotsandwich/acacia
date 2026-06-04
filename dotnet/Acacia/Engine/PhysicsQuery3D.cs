namespace Acacia.Engine;

/// <summary>Controls which 3D colliders are considered by a physics query.</summary>
/// <param name="Layers">Layers that the query can hit. A null layer mask means all layers.</param>
/// <param name="Triggers">Controls whether trigger colliders are included.</param>
/// <param name="HitBackfaces">For ray queries, include triangle backfaces.</param>
/// <param name="Ignore">A node to exclude from the query.</param>
public readonly record struct PhysicsQuery3D(
    LayerMask? Layers = null,
    QueryTriggerMode Triggers = QueryTriggerMode.UseGlobal,
    bool HitBackfaces = false,
    Node? Ignore = null)
{
    internal uint LayerMaskValue => Layers?.Value ?? uint.MaxValue;
}

/// <summary>Controls whether physics queries include trigger colliders.</summary>
public enum QueryTriggerMode : byte
{
    /// <summary>Use the global physics setting.</summary>
    UseGlobal = 0,
    /// <summary>Ignore trigger colliders.</summary>
    Ignore = 1,
    /// <summary>Include trigger and non-trigger colliders.</summary>
    Collide = 2,
    /// <summary>Hit only trigger colliders.</summary>
    Only = 3,
}

[Flags]
public enum PhysicsDebugFlags : uint
{
    None = 0,
    ColliderShapes = 1 << 0,
    ColliderBounds = 1 << 1,
    ContactPoints = 1 << 2,
    ContactNormals = 1 << 3,
    JointAnchors = 1 << 4,
    JointLimits = 1 << 5,
    CenterOfMass = 1 << 6,
    VelocityVectors = 1 << 7,
    SleepingState = 1 << 8,
    CharacterShape = 1 << 9,
    All = uint.MaxValue,
}
