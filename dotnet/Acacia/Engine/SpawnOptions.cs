namespace Acacia.Engine;

/// <summary>Options used when inserting a node subtree into the live world.</summary>
public readonly record struct SpawnOptions
{
    /// <summary>Parent for the spawned root. Null means world root.</summary>
    public Node? Parent { get; init; }

    /// <summary>Optional world-space pose for a 2D spawned root.</summary>
    public NodePose2D? Pose2D { get; init; }

    /// <summary>Optional world-space pose for a 3D spawned root.</summary>
    public NodePose3D? Pose3D { get; init; }

    /// <summary>Optional 3D world-space pose retained until the v1 API deletion audit.</summary>
    public NodePose? WorldPose { get; init; }

    /// <summary>Preserve world-space placement when attaching to a parent.</summary>
    public bool KeepWorldPose { get; init; }

    internal bool HasPlacement => Pose2D.HasValue || Pose3D.HasValue || WorldPose.HasValue;

    internal void ValidatePlacementForRoot(NodeDimension dimension, string name)
    {
        int placements = 0;
        if (Pose2D.HasValue) placements++;
        if (Pose3D.HasValue) placements++;
        if (WorldPose.HasValue) placements++;
        if (placements > 1)
            throw new ArgumentException("SpawnOptions must specify at most one root placement.", name);

        if (Pose2D is { } pose2D)
        {
            RuntimeReferenceGuards.RequireNodePose(pose2D, $"{name}.{nameof(Pose2D)}");
            if (dimension != NodeDimension.D2)
                throw new ArgumentException(
                    $"A {dimension} node has no 2D world pose.",
                    name);
        }

        if (Pose3D is { } pose3D)
        {
            RuntimeReferenceGuards.RequireNodePose(pose3D, $"{name}.{nameof(Pose3D)}");
            if (dimension != NodeDimension.D3)
                throw new ArgumentException(
                    $"A {dimension} node has no 3D world pose.",
                    name);
        }

        if (WorldPose is { } worldPose)
        {
            RuntimeReferenceGuards.RequireNodePose(worldPose, $"{name}.{nameof(WorldPose)}");
            if (dimension != NodeDimension.D3)
                throw new ArgumentException(
                    $"A {dimension} node has no 3D world pose.",
                    name);
        }
    }
}
