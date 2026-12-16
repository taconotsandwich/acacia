using System.Numerics;
using System.Runtime.CompilerServices;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tweening;

internal static class TweenTypedValue<T>
    where T : unmanaged
{
    internal static ValueShape Shape =>
        typeof(T) == typeof(float) ? ValueShape.Float
        : typeof(T) == typeof(Vector2) ? ValueShape.Vec2
        : typeof(T) == typeof(Vector3) ? ValueShape.Vec3
        : typeof(T) == typeof(Vector4) ? ValueShape.Vec4
        : typeof(T) == typeof(Color) ? ValueShape.Color
        : typeof(T) == typeof(Quaternion) ? ValueShape.Quat
        : throw TweenErrors.Create(TweenError.TypeMismatch, $"{typeof(T).Name} is not a supported tween value type.");

    internal static Vector4 Pack(T value)
    {
        if (typeof(T) == typeof(Color))
        {
            Color color = Unsafe.As<T, Color>(ref value);
            var rgba = new Vector4(color.R, color.G, color.B, color.A);
            TweenGuards.RequireVector4(rgba, nameof(value));
            return rgba;
        }
        Vector4 packed = Shape switch
        {
            ValueShape.Float => new(Unsafe.As<T, float>(ref value), 0, 0, 0),
            ValueShape.Vec2 => new(Unsafe.As<T, Vector2>(ref value), 0, 0),
            ValueShape.Vec3 => new(Unsafe.As<T, Vector3>(ref value), 0),
            ValueShape.Vec4 => Unsafe.As<T, Vector4>(ref value),
            ValueShape.Quat => PackQuaternion(Unsafe.As<T, Quaternion>(ref value)),
            _ => throw TweenErrors.Create(TweenError.TypeMismatch),
        };
        TweenGuards.RequireVector4(packed, nameof(value));
        return packed;
    }

    internal static T Unpack(Vector4 value)
    {
        if (typeof(T) == typeof(Color))
        {
            var color = new Color(value.X, value.Y, value.Z, value.W);
            return Unsafe.As<Color, T>(ref color);
        }
        if (typeof(T) == typeof(float))
        {
            float v = value.X;
            return Unsafe.As<float, T>(ref v);
        }
        if (typeof(T) == typeof(Vector2))
        {
            var v = new Vector2(value.X, value.Y);
            return Unsafe.As<Vector2, T>(ref v);
        }
        if (typeof(T) == typeof(Vector3))
        {
            var v = new Vector3(value.X, value.Y, value.Z);
            return Unsafe.As<Vector3, T>(ref v);
        }
        if (typeof(T) == typeof(Vector4))
            return Unsafe.As<Vector4, T>(ref value);
        if (typeof(T) == typeof(Quaternion))
        {
            var v = new Quaternion(value.X, value.Y, value.Z, value.W);
            return Unsafe.As<Quaternion, T>(ref v);
        }
        throw TweenErrors.Create(TweenError.TypeMismatch);
    }

    private static Vector4 PackQuaternion(Quaternion value)
    {
        TweenGuards.RequireQuaternion(value, nameof(value));
        var components = new Vector4(value.X, value.Y, value.Z, value.W);
        float scale = Math.Max(
            Math.Max(Math.Abs(value.X), Math.Abs(value.Y)),
            Math.Max(Math.Abs(value.Z), Math.Abs(value.W))
        );
        return Vector4.Normalize(components / scale);
    }
}
