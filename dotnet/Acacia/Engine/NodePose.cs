using System.Numerics;

namespace Acacia.Engine;

/// <summary>World-space pose used when spawning or cloning a node subtree.</summary>
public readonly record struct NodePose
{
    public NodePose(Vector3 position, Quaternion rotation, Vector3 scale)
    {
        Position = position;
        Rotation = rotation;
        Scale = scale;
        RuntimeReferenceGuards.RequireNodePose(this, nameof(NodePose));
    }

    public Vector3 Position { get; }

    public Quaternion Rotation { get; }

    public Vector3 Scale { get; }

    /// <summary>Identity world-space pose.</summary>
    public static NodePose Identity => new(Vector3.Zero, Quaternion.Identity, Vector3.One);
}
