using System.Numerics;

namespace Acacia.Engine.Physics3D;

public sealed partial class MeshCollider : Collider3D
{
    internal MeshCollider(EntityRef entity)
        : base(entity) { }

    /// <summary>
    /// Replace this collider's geometry with a triangle mesh. <paramref name="vertices"/>
    /// and <paramref name="indices"/> share the same shape as <c>MeshData</c>
    /// (<see cref="ReadOnlySpan{Vector3}"/> positions, <see cref="ReadOnlySpan{UInt32}"/>
    /// triangle-list indices), so render and collision geometry can be fed from one buffer
    /// without an array copy or an index cast.
    /// </summary>
    /// <param name="vertices">Vertex positions in local space. Required and non-empty.</param>
    /// <param name="indices">Triangle-list indices into <paramref name="vertices"/>.
    /// Required and a multiple of three.</param>
    /// <exception cref="ArgumentException">The vertices are empty, the indices are empty
    /// or not a multiple of three, an index is out of range, or a vertex is non-finite.</exception>
    /// <exception cref="System.InvalidOperationException">The native physics layer rejected
    /// the geometry.</exception>
    public unsafe void SetMesh(ReadOnlySpan<Vector3> vertices, ReadOnlySpan<uint> indices)
    {
        int vertexCount = vertices.Length;
        if (vertexCount == 0)
            throw new ArgumentException("MeshCollider vertices must be non-empty.", nameof(vertices));
        if (indices.Length == 0)
            throw new ArgumentException("MeshCollider indices must be non-empty.", nameof(indices));
        if (indices.Length % 3 != 0)
            throw new ArgumentException("MeshCollider indices length must be a multiple of 3.", nameof(indices));

        for (int i = 0; i < vertices.Length; i++)
            RuntimeReferenceGuards.RequireFinite(vertices[i], $"{nameof(vertices)}[{i}]");
        foreach (uint index in indices)
        {
            if (index >= (uint)vertexCount)
                throw new ArgumentException(
                    $"MeshCollider indices contains {index}, out of range for {vertexCount} vertices.",
                    nameof(indices)
                );
        }

        fixed (Vector3* vPtr = vertices)
        fixed (uint* iPtr = indices)
        {
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_mesh_collider_set(
                    Entity.Inner,
                    (IntPtr)vPtr,
                    vertices.Length,
                    (IntPtr)iPtr,
                    indices.Length / 3
                ),
                "Failed to set MeshCollider mesh"
            );
        }
    }
}
