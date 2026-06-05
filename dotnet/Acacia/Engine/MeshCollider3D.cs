using System.Numerics;

namespace Acacia.Engine;

public sealed partial class MeshCollider3D : Collider3D
{
    internal MeshCollider3D(EntityRef entity) : base(entity) { }

    public unsafe void SetMesh(Vector3[] vertices, int[] indices)
    {
        ArgumentNullException.ThrowIfNull(vertices);
        ArgumentNullException.ThrowIfNull(indices);
        if (vertices.Length == 0)
            throw new ArgumentException($"{nameof(vertices)} must contain at least one vertex.", nameof(vertices));
        if (indices.Length == 0)
            throw new ArgumentException($"{nameof(indices)} must contain at least one triangle.", nameof(indices));
        if (indices.Length % 3 != 0)
            throw new System.ArgumentException("indices length must be a multiple of 3");
        for (int i = 0; i < vertices.Length; i++)
            RuntimeReferenceGuards.RequireFinite(vertices[i], $"{nameof(vertices)}[{i}]");
        for (int i = 0; i < indices.Length; i++)
        {
            int index = indices[i];
            if (index < 0 || index >= vertices.Length)
                throw new ArgumentOutOfRangeException(nameof(indices), index, $"{nameof(indices)}[{i}] must reference a vertex in range.");
        }

        fixed (Vector3* vPtr = vertices)
        fixed (int* iPtr = indices)
        {
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_trimesh_collider_set(
                    Entity.Inner,
                    (IntPtr)vPtr,
                    vertices.Length,
                    (IntPtr)iPtr,
                    indices.Length / 3),
                "Failed to set MeshCollider3D mesh");
        }
    }
}
