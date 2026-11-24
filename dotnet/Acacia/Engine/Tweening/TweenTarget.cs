using System.Numerics;
using System.Runtime.CompilerServices;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tweening;

internal enum TweenTransformProperty : byte
{
    LocalPosition2D, LocalPosition3D, LocalRotation2D, LocalRotation3D,
    LocalScale2D, LocalScale3D, WorldPosition2D, WorldPosition3D,
    WorldRotation2D, WorldRotation3D, WorldScale2D, WorldScale3D,
}

internal sealed record TweenTargetBinding(
    EntityRef Entity, TweenTransformProperty? Transform = null,
    TweenBinding? Field = null, string? Name = null,
    TweenTargetBinding? Source = null, TweenValueKind SourceKind = default, byte Mask = 0,
    uint Component = 0, string? FieldPath = null, TweenAdapterBinding? Adapter = null, TweenOutputBinding? Output = null)
{
    internal bool IsConcrete => Name is null && (Source?.IsConcrete ?? true);
}

internal sealed record TweenAdapterBinding(string Kind, uint? Voice = null, ulong? Entity = null,
    ulong? IdLo = null, ulong? IdHi = null, string? Parameter = null,
    ulong? Slot = null, uint? Generation = null, uint? Property = null);

public enum TweenAxis : byte { X, Y, Z }

/// <summary>A typed destination description. No property value is captured until playback.</summary>
public readonly struct TweenTarget<T> where T : unmanaged
{
    internal TweenTargetBinding? Binding { get; }
    internal TweenTarget(TweenTargetBinding binding)
    {
        _ = TweenTypedValue<T>.Kind;
        Binding = binding;
    }

    public static TweenTarget<T> Named(string name)
    {
        TweenErrors.RequireName(name);
        return new(new(default, Name: name));
    }

    public static TweenTarget<T> Field(EntityRef entity, TweenBinding field)
    {
        TweenTargets.RequireEntityIdentity(entity);
        field.Validate(nameof(field));
        if (field.FieldPath is { } path)
            return TweenTargets.Component(entity, TweenBinding<T>.Resolve(field.ComponentType, path));
        return new(new(entity, Field: field));
    }
}

public static partial class TweenTargets
{
    public static TweenTarget<T> Component<T>(EntityRef entity, TweenBinding<T> binding) where T : unmanaged
    {
        RequireEntityIdentity(entity);
        binding.Validate();
        return new(new(entity, Component: binding.ComponentType, FieldPath: binding.FieldPath));
    }

    public static TweenTarget<float> Axis(TweenTarget<Vector2> target, TweenAxis axis)
    { TweenErrors.RequireEnum(axis, nameof(axis)); if (axis == TweenAxis.Z) throw TweenErrors.Create(TweenError.TypeMismatch, nameof(axis)); return Channels(target, (byte)(1 << (byte)axis)); }
    public static TweenTarget<float> Axis(TweenTarget<Vector3> target, TweenAxis axis)
    { TweenErrors.RequireEnum(axis, nameof(axis)); return Channels(target, (byte)(1 << (byte)axis)); }
    public static TweenTarget<float> UniformScale2D(EntityRef entity) => Channels(LocalScale2D(entity), 3);
    public static TweenTarget<float> UniformScale3D(EntityRef entity) => Channels(LocalScale3D(entity), 7);

    private static TweenTarget<float> Channels<T>(TweenTarget<T> target, byte mask) where T : unmanaged
    {
        if (target.Binding is null) throw TweenErrors.Create(TweenError.MissingBinding, "A channel target needs a valid vector source.", nameof(target));
        return new(new(default, Source: target.Binding, SourceKind: TweenTypedValue<T>.Kind, Mask: mask));
    }

    public static TweenTarget<Vector2> LocalPosition2D(EntityRef entity) => Transform<Vector2>(entity, TweenTransformProperty.LocalPosition2D);
    public static TweenTarget<Vector3> LocalPosition3D(EntityRef entity) => Transform<Vector3>(entity, TweenTransformProperty.LocalPosition3D);
    public static TweenTarget<float> LocalRotation2D(EntityRef entity) => Transform<float>(entity, TweenTransformProperty.LocalRotation2D);
    public static TweenTarget<Quaternion> LocalRotation3D(EntityRef entity) => Transform<Quaternion>(entity, TweenTransformProperty.LocalRotation3D);
    public static TweenTarget<Vector2> LocalScale2D(EntityRef entity) => Transform<Vector2>(entity, TweenTransformProperty.LocalScale2D);
    public static TweenTarget<Vector3> LocalScale3D(EntityRef entity) => Transform<Vector3>(entity, TweenTransformProperty.LocalScale3D);
    public static TweenTarget<Vector2> WorldPosition2D(EntityRef entity) => Transform<Vector2>(entity, TweenTransformProperty.WorldPosition2D);
    public static TweenTarget<Vector3> WorldPosition3D(EntityRef entity) => Transform<Vector3>(entity, TweenTransformProperty.WorldPosition3D);
    public static TweenTarget<float> WorldRotation2D(EntityRef entity) => Transform<float>(entity, TweenTransformProperty.WorldRotation2D);
    public static TweenTarget<Quaternion> WorldRotation3D(EntityRef entity) => Transform<Quaternion>(entity, TweenTransformProperty.WorldRotation3D);
    public static TweenTarget<Vector2> WorldScale2D(EntityRef entity) => Transform<Vector2>(entity, TweenTransformProperty.WorldScale2D);
    public static TweenTarget<Vector3> WorldScale3D(EntityRef entity) => Transform<Vector3>(entity, TweenTransformProperty.WorldScale3D);

    private static TweenTarget<T> Transform<T>(EntityRef entity, TweenTransformProperty property) where T : unmanaged
    {
        RequireEntityIdentity(entity);
        return new(new(entity, Transform: property));
    }

    internal static void RequireEntityIdentity(EntityRef entity)
    {
        if ((entity.Inner.Bits >> 32) == 0)
            throw TweenErrors.Create(TweenError.MissingBinding, "A target must identify an entity.", nameof(entity));
    }

    private static void RequireRgba<T>() where T : unmanaged
    {
        if (typeof(T) != typeof(Color) && typeof(T) != typeof(Vector4))
            throw TweenErrors.Create(TweenError.TypeMismatch, "An RGBA target requires Color or Vector4.");
    }
}

internal static class TweenTypedValue<T> where T : unmanaged
{
    internal static TweenValueKind Kind => typeof(T) == typeof(float) ? TweenValueKind.Scalar
        : typeof(T) == typeof(Vector2) ? TweenValueKind.Vector2
        : typeof(T) == typeof(Vector3) ? TweenValueKind.Vector3
        : typeof(T) == typeof(Vector4) ? TweenValueKind.Vector4
        : typeof(T) == typeof(Color) ? TweenValueKind.Color
        : typeof(T) == typeof(Quaternion) ? TweenValueKind.Quaternion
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
        Vector4 packed = Kind switch
        {
            TweenValueKind.Scalar => new(Unsafe.As<T, float>(ref value), 0, 0, 0),
            TweenValueKind.Vector2 => new(Unsafe.As<T, Vector2>(ref value), 0, 0),
            TweenValueKind.Vector3 => new(Unsafe.As<T, Vector3>(ref value), 0),
            TweenValueKind.Vector4 => Unsafe.As<T, Vector4>(ref value),
            TweenValueKind.Quaternion => PackQuaternion(Unsafe.As<T, Quaternion>(ref value)),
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
        if (typeof(T) == typeof(float)) { float v = value.X; return Unsafe.As<float, T>(ref v); }
        if (typeof(T) == typeof(Vector2)) { var v = new Vector2(value.X, value.Y); return Unsafe.As<Vector2, T>(ref v); }
        if (typeof(T) == typeof(Vector3)) { var v = new Vector3(value.X, value.Y, value.Z); return Unsafe.As<Vector3, T>(ref v); }
        if (typeof(T) == typeof(Vector4)) return Unsafe.As<Vector4, T>(ref value);
        if (typeof(T) == typeof(Quaternion)) { var v = new Quaternion(value.X, value.Y, value.Z, value.W); return Unsafe.As<Quaternion, T>(ref v); }
        throw TweenErrors.Create(TweenError.TypeMismatch);
    }

    private static Vector4 PackQuaternion(Quaternion value)
    {
        TweenGuards.RequireQuaternion(value, nameof(value));
        var components = new Vector4(value.X, value.Y, value.Z, value.W);
        float scale = Math.Max(Math.Max(Math.Abs(value.X), Math.Abs(value.Y)),
            Math.Max(Math.Abs(value.Z), Math.Abs(value.W)));
        return Vector4.Normalize(components / scale);
    }
}
