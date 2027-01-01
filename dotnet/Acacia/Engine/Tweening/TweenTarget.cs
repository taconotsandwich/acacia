using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tweening;

/// <summary>A typed destination description. No property value is captured until playback.</summary>
public readonly struct TweenTarget<T>
    where T : unmanaged
{
    internal TweenTargetBinding? Binding { get; }

    internal TweenTarget(TweenTargetBinding binding)
    {
        _ = TweenTypedValue<T>.Shape;
        Binding = binding;
    }
}

/// <summary>Creates every <see cref="TweenTarget{T}"/>: one factory per kind of destination.</summary>
public static partial class TweenTarget
{
    /// <summary>A destination that a <see cref="TweenBindings"/> binds by <paramref name="name"/> when the clip
    /// plays.</summary>
    public static TweenTarget<T> Named<T>(string name)
        where T : unmanaged
    {
        TweenErrors.RequireName(name);
        return new(new(default, Name: name));
    }

    /// <summary>The component field <paramref name="field"/> selects, on <paramref name="entity"/>.</summary>
    [NoRustTwin("Takes the selector binding Tween.Float and Tween.Color take. Rust names the field in TweenBinding.")]
    public static TweenTarget<T> Field<T>(Entity entity, TweenBinding field)
        where T : unmanaged
    {
        RequireEntityIdentity(entity);
        field.Validate(nameof(field));
        if (field.FieldPath is { } path)
            return Component(entity, TweenBinding<T>.Resolve(field.ComponentType, path));
        return new(new(entity, Field: field));
    }

    public static TweenTarget<T> Component<T>(Entity entity, TweenBinding<T> binding)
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

    public static TweenTarget<float> UniformScale2D(Entity entity) => Channels(LocalScale2D(entity), 3);

    public static TweenTarget<float> UniformScale3D(Entity entity) => Channels(LocalScale3D(entity), 7);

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

    public static TweenTarget<Vector2> LocalPosition2D(Entity entity) =>
        Transform<Vector2>(entity, TweenTransformProperty.LocalPosition2D);

    public static TweenTarget<Vector3> LocalPosition3D(Entity entity) =>
        Transform<Vector3>(entity, TweenTransformProperty.LocalPosition3D);

    public static TweenTarget<float> LocalRotation2D(Entity entity) =>
        Transform<float>(entity, TweenTransformProperty.LocalRotation2D);

    public static TweenTarget<Quaternion> LocalRotation3D(Entity entity) =>
        Transform<Quaternion>(entity, TweenTransformProperty.LocalRotation3D);

    public static TweenTarget<Vector2> LocalScale2D(Entity entity) =>
        Transform<Vector2>(entity, TweenTransformProperty.LocalScale2D);

    public static TweenTarget<Vector3> LocalScale3D(Entity entity) =>
        Transform<Vector3>(entity, TweenTransformProperty.LocalScale3D);

    public static TweenTarget<Vector2> WorldPosition2D(Entity entity) =>
        Transform<Vector2>(entity, TweenTransformProperty.WorldPosition2D);

    public static TweenTarget<Vector3> WorldPosition3D(Entity entity) =>
        Transform<Vector3>(entity, TweenTransformProperty.WorldPosition3D);

    public static TweenTarget<float> WorldRotation2D(Entity entity) =>
        Transform<float>(entity, TweenTransformProperty.WorldRotation2D);

    public static TweenTarget<Quaternion> WorldRotation3D(Entity entity) =>
        Transform<Quaternion>(entity, TweenTransformProperty.WorldRotation3D);

    public static TweenTarget<Vector2> WorldScale2D(Entity entity) =>
        Transform<Vector2>(entity, TweenTransformProperty.WorldScale2D);

    public static TweenTarget<Vector3> WorldScale3D(Entity entity) =>
        Transform<Vector3>(entity, TweenTransformProperty.WorldScale3D);

    private static TweenTarget<T> Transform<T>(Entity entity, TweenTransformProperty property)
        where T : unmanaged
    {
        RequireEntityIdentity(entity);
        return new(new(entity, Transform: property));
    }

    internal static void RequireEntityIdentity(Entity entity)
    {
        if ((entity.Bits >> 32) == 0)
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
