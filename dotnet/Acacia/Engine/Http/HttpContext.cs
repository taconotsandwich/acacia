#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Collections.ObjectModel;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine.Http;

public sealed class HttpContext
{
    private readonly IReadOnlyDictionary<string, string> _routeValues;
    private int _worldEnqueued;

    internal HttpContext(
        HttpBackendRequest request,
        IReadOnlyDictionary<string, string> routeValues,
        IServiceProvider services,
        CancellationToken requestAborted
    )
    {
        Request = new ServerHttpRequest(request);
        _routeValues = new ReadOnlyDictionary<string, string>(
            new Dictionary<string, string>(routeValues, StringComparer.Ordinal)
        );
        Services = services;
        RequestAborted = requestAborted;
        Items = new Dictionary<string, object?>(StringComparer.Ordinal);
    }

    public ServerHttpRequest Request { get; }
    public IReadOnlyDictionary<string, string> RouteValues => _routeValues;
    public CancellationToken RequestAborted { get; }
    public IServiceProvider Services { get; }
    public IDictionary<string, object?> Items { get; }

    internal bool WorldEnqueued => Volatile.Read(ref _worldEnqueued) != 0;

    internal void MarkWorldEnqueued()
    {
        if (Interlocked.Exchange(ref _worldEnqueued, 1) != 0)
            throw new InvalidOperationException("A world HTTP request can only be enqueued once.");
    }

    public string RouteValue(string name)
    {
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Route value name must not be empty.", nameof(name));
        return _routeValues.TryGetValue(name, out string? value)
            ? value
            : throw new KeyNotFoundException($"Route value '{name}' is not present.");
    }

    public T? ReadJson<T>()
    {
        return HttpTypeRegistry.Deserialize<T>(Request.Body.Span);
    }

    public T? ReadJson<T>(JsonTypeInfo<T> typeInfo)
    {
        ArgumentNullException.ThrowIfNull(typeInfo);
        return HttpTypeRegistry.Deserialize(Request.Body.Span, typeInfo);
    }

    public T GetRequiredService<T>()
        where T : class
    {
        return Services.GetService(typeof(T)) as T
            ?? throw new InvalidOperationException($"Required HTTP service {typeof(T).FullName} is not registered.");
    }
}
#endif
