namespace Acacia.Engine.Tweening;

internal sealed record TweenTargetBinding(
    EntityRef Entity,
    TweenTransformProperty? Transform = null,
    TweenBinding? Field = null,
    string? Name = null,
    TweenTargetBinding? Source = null,
    ValueShape SourceShape = default,
    byte Mask = 0,
    uint Component = 0,
    string? FieldPath = null,
    TweenAdapterBinding? Adapter = null,
    TweenOutputBinding? Output = null
)
{
    internal bool IsConcrete => Name is null && (Source?.IsConcrete ?? true);
}
