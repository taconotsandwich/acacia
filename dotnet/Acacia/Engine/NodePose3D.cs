using System.Numerics;

namespace Acacia.Engine;

/// <summary>World-space 3D pose used when spawning or cloning a 3D node subtree.</summary>
public readonly record struct NodePose3D
{
    public NodePose3D(Vector3 position, Quaternion rotation, Vector3 scale)
    {
        Position = position;
        Rotation = rotation;
        Scale = scale;
        RuntimeReferenceGuards.RequireNodePose(this, nameof(NodePose3D));
    }

    public Vector3 Position { get; }

    public Quaternion Rotation { get; }

    public Vector3 Scale { get; }

    /// <summary>Identity world-space 3D pose.</summary>
    public static NodePose3D Identity => new(Vector3.Zero, Quaternion.Identity, Vector3.One);
}
