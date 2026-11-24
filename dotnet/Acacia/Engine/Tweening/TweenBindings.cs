namespace Acacia.Engine.Tweening;

public sealed class TweenBindings
{
    internal static TweenBindings Empty { get; } = new();
    private readonly Dictionary<string, (TweenValueKind Kind, TweenTargetBinding Target)> _targets = new(StringComparer.Ordinal);
    private readonly Dictionary<string, Action> _callbacks = new(StringComparer.Ordinal);

    public TweenBindings BindTarget<T>(string name, TweenTarget<T> target) where T : unmanaged
    {
        TweenErrors.RequireName(name);
        if (target.Binding is null || !target.Binding.IsConcrete)
            throw TweenErrors.Create(TweenError.MissingBinding, "A binding must resolve to a concrete target.", nameof(target));
        _targets[name] = (TweenTypedValue<T>.Kind, target.Binding);
        return this;
    }

    public TweenBindings BindCallback(string name, Action callback)
    {
        TweenErrors.RequireName(name);
        ArgumentNullException.ThrowIfNull(callback);
        _callbacks[name] = callback;
        return this;
    }

    internal TweenTargetBinding Resolve(TweenTargetBinding target, TweenValueKind kind)
    {
        if (target.Source is { } source)
        {
            var resolved = Resolve(source, target.SourceKind);
            return ReferenceEquals(resolved, source) ? target : target with { Source = resolved };
        }
        if (target.Name is null) return target;
        if (!_targets.TryGetValue(target.Name, out var binding))
            throw TweenErrors.Create(TweenError.MissingBinding, $"Tween target '{target.Name}' is not bound.");
        if (binding.Kind != kind) throw TweenErrors.Create(TweenError.TypeMismatch, $"Tween target '{target.Name}' has a different value type.");
        return binding.Target;
    }

    internal Action Resolve(string name) => _callbacks.TryGetValue(name, out var callback) ? callback
        : throw TweenErrors.Create(TweenError.MissingBinding, $"Tween callback '{name}' is not bound.");
}
