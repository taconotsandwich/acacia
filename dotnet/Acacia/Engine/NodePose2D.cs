using System.Numerics;

namespace Acacia.Engine;

/// <summary>World-space 2D pose used when spawning or cloning a 2D node subtree.</summary>
public readonly record struct NodePose2D
{
    private readonly Vector2 _scale;
    private readonly bool _isSet;

    public NodePose2D(Vector2 position, float rotation, Vector2 scale)
    {
        Position = position;
        Rotation = rotation;
        _scale = scale;
        _isSet = true;
        RuntimeReferenceGuards.RequireNodePose(this, nameof(NodePose2D));
    }

    public Vector2 Position { get; }

    public float Rotation { get; }

    public Vector2 Scale => _isSet ? _scale : Vector2.One;

    /// <summary>The pose at the origin, not turned and at scale one. An unset pose is this one.</summary>
    public static NodePose2D Identity => default;

    public bool Equals(NodePose2D other) =>
        Position == other.Position && Rotation == other.Rotation && Scale == other.Scale;

    public override int GetHashCode() => HashCode.Combine(Position, Rotation, Scale);

    /// <summary>The matrix of this pose: it scales first, then rotates, then moves.</summary>
    public Matrix3x2 ToMatrix() =>
        Matrix3x2.CreateScale(Scale) * Matrix3x2.CreateRotation(Rotation) * Matrix3x2.CreateTranslation(Position);
}
