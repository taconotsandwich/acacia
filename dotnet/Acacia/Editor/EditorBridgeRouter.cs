namespace Acacia.Editor;

internal sealed class EditorBridgeRouter : IEditorBridge
{
    private readonly Dictionary<string, Func<IReadOnlyDictionary<string, object?>, object?>> valueRoutes = new();
    private readonly Dictionary<string, Action<IReadOnlyDictionary<string, object?>>> voidRoutes = new();

    public EditorBridgeRouter Register<T>(
        string api,
        Func<IReadOnlyDictionary<string, object?>, T> route)
    {
        valueRoutes.Add(api, arguments => route(arguments));
        return this;
    }

    public EditorBridgeRouter Register(
        string api,
        Action<IReadOnlyDictionary<string, object?>> route)
    {
        voidRoutes.Add(api, route);
        return this;
    }

    public T Invoke<T>(string api, IReadOnlyDictionary<string, object?> arguments)
    {
        if (!valueRoutes.TryGetValue(api, out var route))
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
            $"Editor bridge route '{api}' returned {value?.GetType().FullName ?? "null"} for requested type {typeof(T).FullName}.");
    }

    public void Invoke(string api, IReadOnlyDictionary<string, object?> arguments)
    {
        if (!voidRoutes.TryGetValue(api, out var route))
        {
            throw MissingRoute(api);
        }

        route(arguments);
    }

    private static EditorBridgeUnavailableException MissingRoute(string api) =>
        new($"The editor bridge has no route for '{api}'.");
}
