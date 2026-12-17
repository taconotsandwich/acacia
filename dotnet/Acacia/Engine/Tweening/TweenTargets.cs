using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tweening;

public static partial class TweenTargets
{
    public static TweenTarget<T> Component<T>(EntityRef entity, TweenBinding<T> binding)
        where T : unmanaged
    {
        RequireEntityIdentity(entity);
        binding.Validate();
        return new(new(entity, Component: binding.ComponentType, FieldPath: binding.FieldPath));
    }

    public static TweenTarget<float> Axis(TweenTarget<Vector2> target, TweenAxis axis)
    {
        TweenErrors.RequireEnum(axis, nameof(axis));
        if (axis == TweenAxis.Z)
            throw TweenErrors.Create(TweenError.TypeMismatch, nameof(axis));
        return Channels(target, (byte)(1 << (byte)axis));
    }

    public static TweenTarget<float> Axis(TweenTarget<Vector3> target, TweenAxis axis)
    {
        TweenErrors.RequireEnum(axis, nameof(axis));
        return Channels(target, (byte)(1 << (byte)axis));
    }

    public static TweenTarget<float> UniformScale2D(EntityRef entity) => Channels(LocalScale2D(entity), 3);

    public static TweenTarget<float> UniformScale3D(EntityRef entity) => Channels(LocalScale3D(entity), 7);

    private static TweenTarget<float> Channels<T>(TweenTarget<T> target, byte mask)
        where T : unmanaged
    {
        if (target.Binding is null)
            throw TweenErrors.Create(
                TweenError.MissingBinding,
                "A channel target needs a valid vector source.",
                nameof(target)
            );
        return new(new(default, Source: target.Binding, SourceShape: TweenTypedValue<T>.Shape, Mask: mask));
    }

    public static TweenTarget<Vector2> LocalPosition2D(EntityRef entity) =>
        Transform<Vector2>(entity, TweenTransformProperty.LocalPosition2D);

    public static TweenTarget<Vector3> LocalPosition3D(EntityRef entity) =>
        Transform<Vector3>(entity, TweenTransformProperty.LocalPosition3D);

    public static TweenTarget<float> LocalRotation2D(EntityRef entity) =>
        Transform<float>(entity, TweenTransformProperty.LocalRotation2D);

    public static TweenTarget<Quaternion> LocalRotation3D(EntityRef entity) =>
        Transform<Quaternion>(entity, TweenTransformProperty.LocalRotation3D);

    public static TweenTarget<Vector2> LocalScale2D(EntityRef entity) =>
        Transform<Vector2>(entity, TweenTransformProperty.LocalScale2D);

    public static TweenTarget<Vector3> LocalScale3D(EntityRef entity) =>
        Transform<Vector3>(entity, TweenTransformProperty.LocalScale3D);

    public static TweenTarget<Vector2> WorldPosition2D(EntityRef entity) =>
        Transform<Vector2>(entity, TweenTransformProperty.WorldPosition2D);

    public static TweenTarget<Vector3> WorldPosition3D(EntityRef entity) =>
        Transform<Vector3>(entity, TweenTransformProperty.WorldPosition3D);

    public static TweenTarget<float> WorldRotation2D(EntityRef entity) =>
        Transform<float>(entity, TweenTransformProperty.WorldRotation2D);

    public static TweenTarget<Quaternion> WorldRotation3D(EntityRef entity) =>
        Transform<Quaternion>(entity, TweenTransformProperty.WorldRotation3D);

    public static TweenTarget<Vector2> WorldScale2D(EntityRef entity) =>
        Transform<Vector2>(entity, TweenTransformProperty.WorldScale2D);

    public static TweenTarget<Vector3> WorldScale3D(EntityRef entity) =>
        Transform<Vector3>(entity, TweenTransformProperty.WorldScale3D);

    private static TweenTarget<T> Transform<T>(EntityRef entity, TweenTransformProperty property)
        where T : unmanaged
    {
        RequireEntityIdentity(entity);
        return new(new(entity, Transform: property));
    }

    internal static void RequireEntityIdentity(EntityRef entity)
    {
        if ((entity.Inner.Bits >> 32) == 0)
            throw TweenErrors.Create(TweenError.MissingBinding, "A target must identify an entity.", nameof(entity));
    }

    private static void RequireRgba<T>()
        where T : unmanaged
    {
        if (typeof(T) != typeof(Color) && typeof(T) != typeof(Vector4))
            throw TweenErrors.Create(TweenError.TypeMismatch, "An RGBA target requires Color or Vector4.");
    }

    /// <summary>Create a native value destination with a deferred typed setter.</summary>
    /// <remarks>
    /// The initial value seeds retained native storage. Later plays capture its
    /// latest sampled value. Writes coalesce until DrainCallbacks, including
    /// seeking and preview, and run before marker and termination callbacks.
    /// Reset discards undelivered runtime samples and delivers preview restoration.
    /// </remarks>
    public static TweenTarget<T> Output<T>(T initialValue, Action<T> output)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(output);
        return new(new(default, Output: TweenOutputBinding.Create(initialValue, output)));
    }
}
