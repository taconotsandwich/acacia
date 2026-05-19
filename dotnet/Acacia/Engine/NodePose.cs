using System.Numerics;

namespace Acacia.Engine;

/// <summary>World-space pose used when spawning or cloning a node subtree.</summary>
public readonly record struct NodePose(Vector3 Position, Quaternion Rotation, Vector3 Scale)
{
    /// <summary>Identity world-space pose.</summary>
    public static NodePose Identity => new(Vector3.Zero, Quaternion.Identity, Vector3.One);
}
