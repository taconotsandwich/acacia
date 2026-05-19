namespace Acacia.Engine;

/// <summary>Options used when inserting a node subtree into the live world.</summary>
public readonly record struct SpawnOptions
{
    /// <summary>Parent for the spawned root. Null means world root.</summary>
    public Node? Parent { get; init; }

    /// <summary>Optional world-space pose for the spawned root.</summary>
    public NodePose? WorldPose { get; init; }

    /// <summary>Preserve world-space placement when attaching to a parent.</summary>
    public bool KeepWorldPose { get; init; }
}
