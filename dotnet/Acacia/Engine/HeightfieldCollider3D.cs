using System.Numerics;

namespace Acacia.Engine;

public sealed partial class HeightfieldCollider3D : Collider3D
{
    internal HeightfieldCollider3D(EntityRef entity) : base(entity) { }

    public unsafe void SetHeightfield(float[,] heights, Vector3 scale)
    {
        if (heights == null)
            return;

        int rows = heights.GetLength(0);
        int cols = heights.GetLength(1);
        float[] flat = new float[rows * cols];
        for (int r = 0; r < rows; r++)
            for (int c = 0; c < cols; c++)
                flat[r * cols + c] = heights[r, c];

        fixed (float* ptr = flat)
        {
            NativeMethods.acacia_heightfield_collider_set(
                Entity.Inner,
                (IntPtr)ptr,
                rows,
                cols,
                scale.X,
                scale.Y,
                scale.Z);
        }
    }
}
