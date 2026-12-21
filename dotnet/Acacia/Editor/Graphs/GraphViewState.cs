using System.Numerics;

namespace Acacia.Editor.Graphs;

public sealed record GraphViewState
{
    public Vector2 Pan { get; init; }

    public float Zoom { get; init; } = 1.0f;

    public IReadOnlyList<GraphElementId> Selection { get; init; } = Array.Empty<GraphElementId>();

    public GraphElementId? Primary { get; init; }
}
