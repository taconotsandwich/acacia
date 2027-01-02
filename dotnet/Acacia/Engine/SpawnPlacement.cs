namespace Acacia.Engine;

/// <summary>
/// The world-space pose of a spawned root, in 2D or in 3D. The unset value is the identity pose in 2D.
/// </summary>
public readonly record struct SpawnPlacement
{
    private readonly NodePose2D _pose2D;
    private readonly NodePose3D _pose3D;
    private readonly bool _is3D;

    private SpawnPlacement(NodePose2D pose2D, NodePose3D pose3D, bool is3D)
    {
        _pose2D = pose2D;
        _pose3D = pose3D;
        _is3D = is3D;
    }

    /// <summary>The pose of a 2D root.</summary>
    public static SpawnPlacement D2(NodePose2D pose) => new(pose, default, is3D: false);

    /// <summary>The pose of a 3D root.</summary>
    public static SpawnPlacement D3(NodePose3D pose) => new(default, pose, is3D: true);

    /// <summary>The pose of a 2D root.</summary>
    public static SpawnPlacement From(NodePose2D pose) => D2(pose);

    /// <summary>The pose of a 3D root.</summary>
    public static SpawnPlacement From(NodePose3D pose) => D3(pose);

    /// <summary>The pose of a 2D root.</summary>
    public static implicit operator SpawnPlacement(NodePose2D pose) => D2(pose);

    /// <summary>The pose of a 3D root.</summary>
    public static implicit operator SpawnPlacement(NodePose3D pose) => D3(pose);

    internal NodePose2D? Pose2D => _is3D ? null : _pose2D;

    internal NodePose3D? Pose3D => _is3D ? _pose3D : null;
}
