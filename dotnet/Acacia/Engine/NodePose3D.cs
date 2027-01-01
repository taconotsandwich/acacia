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

    /// <summary>The matrix of this pose: it scales first, then rotates, then moves.</summary>
    public Matrix4x4 ToMatrix() =>
        Matrix4x4.CreateScale(Scale)
        * Matrix4x4.CreateFromQuaternion(Rotation)
        * Matrix4x4.CreateTranslation(Position);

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
