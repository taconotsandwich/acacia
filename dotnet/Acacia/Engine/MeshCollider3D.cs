using System.Numerics;

namespace Acacia.Engine;

public sealed partial class MeshCollider3D : Collider3D
{
    internal MeshCollider3D(EntityRef entity) : base(entity) { }

    public unsafe void SetMesh(Vector3[] vertices, int[] indices)
    {
        if (vertices == null || indices == null)
            return;
        if (indices.Length % 3 != 0)
            throw new System.ArgumentException("indices length must be a multiple of 3");

        fixed (Vector3* vPtr = vertices)
        fixed (int* iPtr = indices)
        {
            NativeMethods.acacia_trimesh_collider_set(
                Entity.Inner,
                (IntPtr)vPtr,
                vertices.Length,
                (IntPtr)iPtr,
                indices.Length / 3);
        }
    }
}
