using System.Numerics;

namespace Acacia.Engine;

/// <summary>World-space 3D pose used when spawning or cloning a 3D node subtree.</summary>
public readonly record struct NodePose3D
{
    private readonly Quaternion _rotation;
    private readonly Vector3 _scale;
    private readonly bool _isSet;

    public NodePose3D(Vector3 position, Quaternion rotation, Vector3 scale)
    {
        Position = position;
        _rotation = rotation;
        _scale = scale;
        _isSet = true;
        RuntimeReferenceGuards.RequireNodePose(this, nameof(NodePose3D));
    }

    public Vector3 Position { get; }

    public Quaternion Rotation => _isSet ? _rotation : Quaternion.Identity;

    public Vector3 Scale => _isSet ? _scale : Vector3.One;

    /// <summary>The pose at the origin, not turned and at scale one. An unset pose is this one.</summary>
    public static NodePose3D Identity => default;

    public bool Equals(NodePose3D other) =>
        Position == other.Position && Rotation == other.Rotation && Scale == other.Scale;

    public override int GetHashCode() => HashCode.Combine(Position, Rotation, Scale);

    /// <summary>The matrix of this pose: it scales first, then rotates, then moves.</summary>
    public Matrix4x4 ToMatrix() =>
        Matrix4x4.CreateScale(Scale) * Matrix4x4.CreateFromQuaternion(Rotation) * Matrix4x4.CreateTranslation(Position);

    /// <summary>
    /// The pose of <paramref name="matrix"/>, or <see langword="null"/> when it flattens space.
    /// </summary>
    public static NodePose3D? FromMatrix(Matrix4x4 matrix) =>
        matrix.GetDeterminant() is not 0f and var determinant
        && float.IsFinite(determinant)
        && Matrix4x4.Decompose(matrix, out Vector3 scale, out Quaternion rotation, out Vector3 position)
            ? new NodePose3D(position, rotation, scale)
            : null;
}
