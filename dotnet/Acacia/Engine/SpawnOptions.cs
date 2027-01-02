namespace Acacia.Engine;

/// <summary>How a spawned, cloned or created node enters the world.</summary>
public readonly record struct SpawnOptions
{
    /// <summary>The parent of the new root. Null makes it a root of the world.</summary>
    public Node? Parent { get; init; }

    /// <summary>The world-space pose of the new root, in the root's own dimension.</summary>
    public SpawnPlacement? Placement { get; init; }

    /// <summary>Keep the world-space pose when the root is attached to its parent.</summary>
    public bool KeepWorldPose { get; init; }

    internal NodePose2D? Pose2D => Placement?.Pose2D;

    internal NodePose3D? Pose3D => Placement?.Pose3D;

    internal void ValidatePlacementForRoot(NodeDimension dimension, string name)
    {
        if (Pose2D is not null && dimension != NodeDimension.D2)
            throw new ArgumentException($"A {dimension} node has no 2D world pose.", name);
        if (Pose3D is not null && dimension != NodeDimension.D3)
            throw new ArgumentException($"A {dimension} node has no 3D world pose.", name);
    }
}
