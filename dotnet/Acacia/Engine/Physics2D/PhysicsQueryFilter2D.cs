#nullable enable
using Acacia.Engine.Physics;

namespace Acacia.Engine.Physics2D;

/// <summary>
/// Filter for 2D physics queries.
/// </summary>
/// <param name="Layers">Layers the query can hit. <c>null</c> means all layers.</param>
/// <param name="TriggerMode">Controls whether trigger colliders are included.</param>
/// <param name="Ignore">A node to exclude from the query.</param>
public readonly record struct PhysicsQueryFilter2D(
    PhysicsLayerMask? Layers = null,
    QueryTriggerMode2D TriggerMode = QueryTriggerMode2D.UseGlobal,
    Node? Ignore = null
)
{
    internal uint LayerMaskValue => Layers?.Value ?? uint.MaxValue;
}
