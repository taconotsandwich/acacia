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

    /// <summary>The matrix of this pose: it scales first, then rotates, then moves.</summary>
    public Matrix3x2 ToMatrix() =>
        Matrix3x2.CreateScale(Scale) * Matrix3x2.CreateRotation(Rotation) * Matrix3x2.CreateTranslation(Position);
}
