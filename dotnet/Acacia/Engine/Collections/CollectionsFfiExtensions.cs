using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Collections;

internal static class CollectionsFfiExtensions
{
    internal static Vec3 AsFfi(this Vector3 value) =>
        new()
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };

    internal static Vector3 FromFfi(this Vec3 value) => new(value.X, value.Y, value.Z);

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
