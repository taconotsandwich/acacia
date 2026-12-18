using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics3D;

/// <summary>Controls which 3D colliders are considered by a physics query.</summary>
/// <param name="Layers">Layers that the query can hit. A null layer mask means all layers.</param>
/// <param name="TriggerMode">Controls whether trigger colliders are included.</param>
/// <param name="HitBackfaces">For ray queries, include triangle backfaces.</param>
/// <param name="Ignore">A node to exclude from the query.</param>
public readonly record struct PhysicsQueryFilter3D(
    PhysicsLayerMask? Layers = null,
    QueryTriggerMode3D TriggerMode = QueryTriggerMode3D.UseGlobal,
    bool HitBackfaces = false,
    Node? Ignore = null
)
{
    internal uint LayerMaskValue => Layers?.Value ?? uint.MaxValue;
}
