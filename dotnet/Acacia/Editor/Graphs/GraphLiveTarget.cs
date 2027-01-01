using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphLiveTarget
{
    /// <summary>The running node this target is about.</summary>
    public NodeId Entity { get; init; }

    public string Label { get; init; } = string.Empty;
}
