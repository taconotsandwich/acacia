using System.Numerics;

namespace Acacia.Engine.Physics3D;

public sealed partial class HeightfieldCollider : Collider3D
{
    internal HeightfieldCollider(EntityRef entity)
        : base(entity) { }

    public unsafe void SetHeightfield(float[,] heights, Vector3 scale)
    {
        ArgumentNullException.ThrowIfNull(heights);
        scale = PhysicsGuards.RequirePositive(scale, nameof(scale));

        int rows = heights.GetLength(0);
        int cols = heights.GetLength(1);
        if (rows == 0 || cols == 0)
            throw new ArgumentException($"{nameof(heights)} must have non-zero dimensions.", nameof(heights));
        float[] flat = new float[rows * cols];
        for (int r = 0; r < rows; r++)
        for (int c = 0; c < cols; c++)
        {
            RuntimeReferenceGuards.RequireFinite(heights[r, c], $"{nameof(heights)}[{r},{c}]");
            flat[r * cols + c] = heights[r, c];
        }

        fixed (float* ptr = flat)
        {
            PhysicsGuards.ThrowIfFailed(
                NativeMethods.acacia_heightfield_collider_set(
                    Entity.Inner,
                    (IntPtr)ptr,
                    rows,
                    cols,
                    scale.X,
                    scale.Y,
                    scale.Z
                ),
                "Failed to set HeightfieldCollider data"
            );
        }
    }
}
