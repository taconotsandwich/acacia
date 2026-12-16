namespace Acacia.Editor;

internal sealed class EditorBridgeRouter : IEditorBridge
{
    private readonly Dictionary<string, Func<IReadOnlyDictionary<string, object?>, object?>> _valueRoutes = new();
    private readonly Dictionary<string, Action<IReadOnlyDictionary<string, object?>>> _voidRoutes = new();

    public EditorBridgeRouter Register<T>(string api, Func<IReadOnlyDictionary<string, object?>, T> route)
    {
        _valueRoutes.Add(api, arguments => route(arguments));
        return this;
    }

    public EditorBridgeRouter Register(string api, Action<IReadOnlyDictionary<string, object?>> route)
    {
        _voidRoutes.Add(api, route);
        return this;
    }

    public T Invoke<T>(string api, IReadOnlyDictionary<string, object?> arguments)
    {
        if (!_valueRoutes.TryGetValue(api, out var route))
        {
            throw MissingRoute(api);
        }

        var value = route(arguments);
        if (value is T typed)
        {
            return typed;
        }

        if (value is null && default(T) is null)
        {
            return default!;
        }

        throw new InvalidOperationException(
            $"Editor bridge route '{api}' returned {value?.GetType().FullName ?? "null"} for requested type "
                + $"{typeof(T).FullName}."
        );
    }

    public void Invoke(string api, IReadOnlyDictionary<string, object?> arguments)
    {
        if (!_voidRoutes.TryGetValue(api, out var route))
        {
            throw MissingRoute(api);
        }

        route(arguments);
    }

    private static EditorBridgeUnavailableException MissingRoute(string api) =>
        new($"The editor bridge has no route for '{api}'.");
}
