using System.Numerics;

namespace Acacia.Engine;

/// <summary>World-space 2D pose used when spawning or cloning a 2D node subtree.</summary>
public readonly record struct NodePose2D
{
    public NodePose2D(Vector2 position, float rotation, Vector2 scale)
    {
        Position = position;
        Rotation = rotation;
        Scale = scale;
        RuntimeReferenceGuards.RequireNodePose(this, nameof(NodePose2D));
    }

    public Vector2 Position { get; }

    public float Rotation { get; }

    public Vector2 Scale { get; }

    /// <summary>Identity world-space 2D pose.</summary>
    public static NodePose2D Identity => new(Vector2.Zero, 0f, Vector2.One);
}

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
