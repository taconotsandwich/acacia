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
