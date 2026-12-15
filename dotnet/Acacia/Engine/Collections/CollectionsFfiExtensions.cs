using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Collections;

internal static class CollectionsFfiExtensions
{
    internal static FfiAabb3D AsFfi(this Aabb3D box) =>
        new()
        {
            Min = new Vec3
            {
                X = box.Min.X,
                Y = box.Min.Y,
                Z = box.Min.Z,
            },
            Max = new Vec3
            {
                X = box.Max.X,
                Y = box.Max.Y,
                Z = box.Max.Z,
            },
        };
}
