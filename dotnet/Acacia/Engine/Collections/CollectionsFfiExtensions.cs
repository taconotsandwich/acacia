using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Collections;

internal static class CollectionsFfiExtensions
{
    internal static Vec2 AsFfi(this Vector2 value) => new() { X = value.X, Y = value.Y };

    internal static Vector2 FromFfi(this Vec2 value) => new(value.X, value.Y);

    internal static FfiRect AsFfi(this Rect rect) => new() { Min = rect.Min.AsFfi(), Max = rect.Max.AsFfi() };

    internal static Vec3 AsFfi(this Vector3 value) =>
        new()
        {
            X = value.X,
            Y = value.Y,
            Z = value.Z,
        };

    internal static Vector3 FromFfi(this Vec3 value) => new(value.X, value.Y, value.Z);

    internal static FfiPlane AsFfi(this Plane plane) => new() { Normal = plane.Normal.AsFfi(), D = plane.D };

    internal static FfiFrustum AsFfi(this Frustum frustum) =>
        new()
        {
            Left = frustum.Left.AsFfi(),
            Right = frustum.Right.AsFfi(),
            Bottom = frustum.Bottom.AsFfi(),
            Top = frustum.Top.AsFfi(),
            Near = frustum.Near.AsFfi(),
            Far = frustum.Far.AsFfi(),
        };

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
