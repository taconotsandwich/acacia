#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Collections.ObjectModel;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine;

internal delegate ValueTask<HttpResult> HttpHandler(HttpContext context);

internal delegate HttpResult WorldHttpHandler(HttpContext context);

public delegate ValueTask<HttpResult> HttpNext(HttpContext context);

public delegate ValueTask<HttpResult> HttpMiddleware(HttpContext context, HttpNext next);

public sealed class HttpRoute
{
    private readonly HttpServer _server;
    internal readonly HttpRouteDefinition Definition;

    internal HttpRoute(HttpServer server, HttpRouteDefinition definition)
    {
        _server = server;
        Definition = definition;
    }

    public string Method => Definition.Method;
    public string Pattern => Definition.Pattern.Template;
    public bool UsesWorld => Definition.WorldHandler is not null;

    public HttpRoute Use(HttpMiddleware middleware)
    {
        ArgumentNullException.ThrowIfNull(middleware);
        _server.MutateRoutes(Definition.RouteEpoch, () => Definition.Middleware.Add(middleware));
        return this;
    }
}

public sealed class HttpRouteGroup
{
    private readonly HttpServer _server;
    internal readonly HttpRouteGroupDefinition Definition;

    internal HttpRouteGroup(HttpServer server, HttpRouteGroupDefinition definition)
    {
        _server = server;
        Definition = definition;
    }

    public string Prefix => Definition.Prefix;

    public HttpRouteGroup Group(string prefix)
    {
        string combined = HttpRoutePattern.Combine(Definition.Prefix, prefix);
        var definition = new HttpRouteGroupDefinition(combined, Definition, Definition.RouteEpoch);
        _server.MutateRoutes(Definition.RouteEpoch, () => Definition.Children.Add(definition));
        return new HttpRouteGroup(_server, definition);
    }

    public HttpRouteGroup Use(HttpMiddleware middleware)
    {
        ArgumentNullException.ThrowIfNull(middleware);
        _server.MutateRoutes(Definition.RouteEpoch, () => Definition.Middleware.Add(middleware));
        return this;
    }

    public HttpRoute Map(
        string method,
        string pattern,
        Func<HttpContext, HttpResult> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        return AddRoute(
            method,
            pattern,
            context => ValueTask.FromResult(handler(context)),
            null);
    }

    public HttpRoute Map(
        string method,
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        return AddRoute(
            method,
            pattern,
            context => handler(context, context.RequestAborted),
            null);
    }

    public HttpRoute MapWorld(
        string method,
        string pattern,
        Func<HttpContext, HttpResult> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        return AddRoute(method, pattern, null, new WorldHttpHandler(handler));
    }

    public HttpRoute MapGet(string pattern, Func<HttpContext, HttpResult> handler) =>
        Map("GET", pattern, handler);

    public HttpRoute MapGet(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Map("GET", pattern, handler);

    public HttpRoute MapPost(string pattern, Func<HttpContext, HttpResult> handler) =>
        Map("POST", pattern, handler);

    public HttpRoute MapPost(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Map("POST", pattern, handler);

    public HttpRoute MapPut(string pattern, Func<HttpContext, HttpResult> handler) =>
        Map("PUT", pattern, handler);

    public HttpRoute MapPut(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Map("PUT", pattern, handler);

    public HttpRoute MapPatch(string pattern, Func<HttpContext, HttpResult> handler) =>
        Map("PATCH", pattern, handler);

    public HttpRoute MapPatch(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Map("PATCH", pattern, handler);

    public HttpRoute MapDelete(string pattern, Func<HttpContext, HttpResult> handler) =>
        Map("DELETE", pattern, handler);

    public HttpRoute MapDelete(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Map("DELETE", pattern, handler);

    public HttpRoute MapWorldGet(string pattern, Func<HttpContext, HttpResult> handler) =>
        MapWorld("GET", pattern, handler);

    public HttpRoute MapWorldPost(string pattern, Func<HttpContext, HttpResult> handler) =>
        MapWorld("POST", pattern, handler);

    public HttpRoute MapGet<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapGet(pattern, context => HttpResults.Json(handler(context), responseType));
    }

    public HttpRoute MapGet<TResponse>(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<TResponse>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapGet(pattern, async (context, cancellationToken) => HttpResults.Json(
            await handler(context, cancellationToken).ConfigureAwait(false),
            responseType));
    }

    public HttpRoute MapPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPost(pattern, context =>
            InvokeJson(context, requestType, request =>
                HttpResults.Json(handler(request, context), responseType)));
    }

    public HttpRoute MapPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPost(pattern, (context, _) => InvokeJsonAsync(
            context,
            requestType,
            async request => HttpResults.Json(
                await handler(request, context, context.RequestAborted).ConfigureAwait(false),
                responseType)));
    }

    public HttpRoute MapPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, HttpResult> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        return MapPost(pattern, context =>
            InvokeJson(context, requestType, request => handler(request, context)));
    }

    public HttpRoute MapPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<HttpResult>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        return MapPost(pattern, (context, _) => InvokeJsonAsync(
            context,
            requestType,
            request => handler(request, context, context.RequestAborted)));
    }

    public HttpRoute MapPut<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPut(pattern, context =>
            InvokeJson(context, requestType, request =>
                HttpResults.Json(handler(request, context), responseType)));
    }

    public HttpRoute MapPut<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPut(pattern, (context, _) => InvokeJsonAsync(
            context,
            requestType,
            async request => HttpResults.Json(
                await handler(request, context, context.RequestAborted).ConfigureAwait(false),
                responseType)));
    }

    public HttpRoute MapPatch<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPatch(pattern, context =>
            InvokeJson(context, requestType, request =>
                HttpResults.Json(handler(request, context), responseType)));
    }

    public HttpRoute MapPatch<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPatch(pattern, (context, _) => InvokeJsonAsync(
            context,
            requestType,
            async request => HttpResults.Json(
                await handler(request, context, context.RequestAborted).ConfigureAwait(false),
                responseType)));
    }

    public HttpRoute MapDelete<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapDelete(pattern, context => HttpResults.Json(handler(context), responseType));
    }

    public HttpRoute MapDelete<TResponse>(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<TResponse>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapDelete(pattern, async (context, cancellationToken) => HttpResults.Json(
            await handler(context, cancellationToken).ConfigureAwait(false),
            responseType));
    }

    public HttpRoute MapWorldGet<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapWorldGet(pattern, context => HttpResults.Json(handler(context), responseType));
    }

    public HttpRoute MapWorldPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapWorldPost(pattern, context => InvokeJson(
            context,
            requestType,
            request => HttpResults.Json(handler(request, context), responseType)));
    }

    public HttpRoute MapWorldPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, HttpResult> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        return MapWorldPost(pattern, context => InvokeJson(
            context,
            requestType,
            request => handler(request, context)));
    }

    private HttpRoute AddRoute(
        string method,
        string pattern,
        HttpHandler? handler,
        WorldHttpHandler? worldHandler)
    {
        string normalizedMethod = HttpRoutePattern.NormalizeMethod(method);
        string combined = HttpRoutePattern.Combine(Definition.Prefix, pattern);
        var route = new HttpRouteDefinition(
            normalizedMethod,
            HttpRoutePattern.Parse(combined),
            Definition,
            handler,
            worldHandler);
        _server.MutateRoutes(Definition.RouteEpoch, () => _server.AddRoute(route));
        return new HttpRoute(_server, route);
    }

    private static HttpResult InvokeJson<TRequest>(
        HttpContext context,
        JsonTypeInfo<TRequest> requestType,
        Func<TRequest, HttpResult> handler)
    {
        if (!HasJsonContentType(context))
            return HttpResults.Status(415);
        try
        {
            TRequest? request = context.ReadJson(requestType);
            return handler(request!);
        }
        catch (JsonException)
        {
            return HttpResults.BadRequest();
        }
        catch (NotSupportedException)
        {
            return HttpResults.BadRequest();
        }
    }

    private static async ValueTask<HttpResult> InvokeJsonAsync<TRequest>(
        HttpContext context,
        JsonTypeInfo<TRequest> requestType,
        Func<TRequest, ValueTask<HttpResult>> handler)
    {
        if (!HasJsonContentType(context))
            return HttpResults.Status(415);
        TRequest? request;
        try
        {
            request = context.ReadJson(requestType);
        }
        catch (JsonException)
        {
            return HttpResults.BadRequest();
        }
        catch (NotSupportedException)
        {
            return HttpResults.BadRequest();
        }
        return await handler(request!).ConfigureAwait(false);
    }

    private static bool HasJsonContentType(HttpContext context)
    {
        if (!context.Request.TryGetHeader("Content-Type", out IReadOnlyList<string>? values)
            || values is null)
        {
            return false;
        }
        foreach (string value in values)
        {
            string mediaType = value.Split(';', 2)[0].Trim();
            if (string.Equals(mediaType, "application/json", StringComparison.OrdinalIgnoreCase)
                || mediaType.StartsWith("application/", StringComparison.OrdinalIgnoreCase)
                    && mediaType.EndsWith("+json", StringComparison.OrdinalIgnoreCase))
            {
                return true;
            }
        }
        return false;
    }
}

internal sealed class HttpRouteGroupDefinition
{
    internal HttpRouteGroupDefinition(
        string prefix,
        HttpRouteGroupDefinition? parent,
        int routeEpoch)
    {
        Prefix = prefix;
        Parent = parent;
        RouteEpoch = routeEpoch;
    }

    internal string Prefix { get; }
    internal HttpRouteGroupDefinition? Parent { get; }
    internal int RouteEpoch { get; }
    internal List<HttpMiddleware> Middleware { get; } = new();
    internal List<HttpRouteGroupDefinition> Children { get; } = new();
}

internal sealed class HttpRouteDefinition
{
    internal HttpRouteDefinition(
        string method,
        HttpRoutePattern pattern,
        HttpRouteGroupDefinition group,
        HttpHandler? handler,
        WorldHttpHandler? worldHandler)
    {
        Method = method;
        Pattern = pattern;
        Group = group;
        Handler = handler;
        WorldHandler = worldHandler;
    }

    internal string Method { get; }
    internal HttpRoutePattern Pattern { get; }
    internal HttpRouteGroupDefinition Group { get; }
    internal int RouteEpoch => Group.RouteEpoch;
    internal HttpHandler? Handler { get; }
    internal WorldHttpHandler? WorldHandler { get; }
    internal List<HttpMiddleware> Middleware { get; } = new();

    internal IReadOnlyList<HttpMiddleware> CollectMiddleware()
    {
        var groups = new Stack<HttpRouteGroupDefinition>();
        for (HttpRouteGroupDefinition? group = Group; group is not null; group = group.Parent)
            groups.Push(group);

        var middleware = new List<HttpMiddleware>();
        while (groups.TryPop(out HttpRouteGroupDefinition? group))
            middleware.AddRange(group.Middleware);
        middleware.AddRange(Middleware);
        return middleware;
    }
}

internal sealed class HttpRoutePattern
{
    private HttpRoutePattern(string template, IReadOnlyList<HttpRouteSegment> segments)
    {
        Template = template;
        Segments = segments;
    }

    internal string Template { get; }
    internal IReadOnlyList<HttpRouteSegment> Segments { get; }

    internal static HttpRoutePattern Parse(string pattern)
    {
        string normalized = NormalizeRoutePath(pattern);
        if (normalized is "/health/live" or "/health/ready" or "/metrics")
            throw new ArgumentException($"HTTP route '{normalized}' is reserved by the server.", nameof(pattern));
        if (normalized == "/")
            return new HttpRoutePattern(normalized, Array.Empty<HttpRouteSegment>());

        string[] rawSegments = normalized[1..].Split('/');
        var segments = new List<HttpRouteSegment>(rawSegments.Length);
        var parameterNames = new HashSet<string>(StringComparer.Ordinal);

        for (int index = 0; index < rawSegments.Length; index++)
        {
            string raw = rawSegments[index];
            if (raw.StartsWith('{') || raw.EndsWith('}'))
            {
                if (!raw.StartsWith('{') || !raw.EndsWith('}') || raw.Length < 3)
                    throw new ArgumentException($"Invalid route segment '{raw}'.", nameof(pattern));

                string name = raw[1..^1];
                bool catchAll = name.StartsWith('*');
                if (catchAll)
                    name = name[1..];
                if (!IsParameterName(name))
                    throw new ArgumentException($"Invalid route parameter name '{name}'.", nameof(pattern));
                if (!parameterNames.Add(name))
                    throw new ArgumentException($"Route parameter '{name}' is duplicated.", nameof(pattern));
                if (catchAll && index != rawSegments.Length - 1)
                    throw new ArgumentException("A catch-all route parameter must be the final segment.", nameof(pattern));
                segments.Add(new HttpRouteSegment(name, catchAll ? HttpRouteSegmentKind.CatchAll : HttpRouteSegmentKind.Parameter));
                continue;
            }

            if (raw.Contains('{') || raw.Contains('}'))
                throw new ArgumentException($"Invalid route segment '{raw}'.", nameof(pattern));
            segments.Add(new HttpRouteSegment(DecodeSegment(raw), HttpRouteSegmentKind.Literal));
        }

        return new HttpRoutePattern(normalized, segments.AsReadOnly());
    }

    internal static string Combine(string prefix, string pattern)
    {
        string normalizedPrefix = string.IsNullOrEmpty(prefix) ? "" : NormalizeRoutePath(prefix);
        string normalizedPattern = NormalizeRoutePath(pattern);
        if (normalizedPrefix is "" or "/")
            return normalizedPattern;
        if (normalizedPattern == "/")
            return normalizedPrefix;
        return normalizedPrefix + normalizedPattern;
    }

    internal static string NormalizeRequestPath(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
            throw new ArgumentException("HTTP request path must not be empty.", nameof(path));
        if (!path.StartsWith('/'))
            throw new ArgumentException("HTTP request path must start with '/'.", nameof(path));
        if (path.Contains('?') || path.Contains('#'))
            throw new ArgumentException("HTTP request path must not include a query or fragment.", nameof(path));
        if (path.Contains("//", StringComparison.Ordinal))
            throw new ArgumentException("HTTP request path must not contain empty segments.", nameof(path));
        if (path.Length > 1 && path.EndsWith('/'))
            throw new ArgumentException("HTTP request path must not end with '/'.", nameof(path));
        return path;
    }

    internal static string NormalizeMethod(string method)
    {
        if (string.IsNullOrWhiteSpace(method))
            throw new ArgumentException("HTTP method must not be empty.", nameof(method));

        string normalized = method.Trim().ToUpperInvariant();
        foreach (char value in normalized)
        {
            if (!char.IsAsciiLetterOrDigit(value) && !"!#$%&'*+-.^_`|~".Contains(value))
                throw new ArgumentException("HTTP method contains invalid characters.", nameof(method));
        }
        return normalized;
    }

    private static string NormalizeRoutePath(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
            throw new ArgumentException("HTTP route path must not be empty.", nameof(path));

        string normalized = path.Trim();
        if (normalized.Contains('?') || normalized.Contains('#'))
            throw new ArgumentException("HTTP route path must not include a query or fragment.", nameof(path));
        if (!normalized.StartsWith('/'))
            normalized = "/" + normalized;
        if (normalized.Contains("//", StringComparison.Ordinal))
            throw new ArgumentException("HTTP route path must not contain empty segments.", nameof(path));
        if (normalized.Length > 1 && normalized.EndsWith('/'))
            throw new ArgumentException("HTTP route path must not end with '/'.", nameof(path));
        return normalized;
    }

    private static bool IsParameterName(string value)
    {
        if (string.IsNullOrEmpty(value) || !(char.IsAsciiLetter(value[0]) || value[0] == '_'))
            return false;
        for (int index = 1; index < value.Length; index++)
        {
            if (!(char.IsAsciiLetterOrDigit(value[index]) || value[index] == '_'))
                return false;
        }
        return true;
    }

    internal static string DecodeSegment(string value)
    {
        byte[] input;
        try
        {
            input = RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
        }
        catch (EncoderFallbackException exception)
        {
            throw new ArgumentException("HTTP path segment is not valid UTF-8.", nameof(value), exception);
        }

        byte[] output = new byte[input.Length];
        int read = 0;
        int written = 0;
        while (read < input.Length)
        {
            if (input[read] != (byte)'%')
            {
                output[written++] = input[read++];
                continue;
            }
            if (read + 2 >= input.Length
                || !TryHex(input[read + 1], out byte high)
                || !TryHex(input[read + 2], out byte low))
            {
                throw new ArgumentException("HTTP path segment contains an invalid percent escape.", nameof(value));
            }
            output[written++] = (byte)((high << 4) | low);
            read += 3;
        }

        try
        {
            return RuntimeReferenceGuards.StrictUtf8.GetString(output.AsSpan(0, written));
        }
        catch (DecoderFallbackException exception)
        {
            throw new ArgumentException("HTTP path segment does not decode to valid UTF-8.", nameof(value), exception);
        }
    }

    private static bool TryHex(byte value, out byte decoded)
    {
        if (value is >= (byte)'0' and <= (byte)'9')
        {
            decoded = (byte)(value - (byte)'0');
            return true;
        }
        if (value is >= (byte)'a' and <= (byte)'f')
        {
            decoded = (byte)(value - (byte)'a' + 10);
            return true;
        }
        if (value is >= (byte)'A' and <= (byte)'F')
        {
            decoded = (byte)(value - (byte)'A' + 10);
            return true;
        }
        decoded = 0;
        return false;
    }
}

internal enum HttpRouteSegmentKind : byte
{
    Literal,
    Parameter,
    CatchAll,
}

internal readonly record struct HttpRouteSegment(string Value, HttpRouteSegmentKind Kind);

internal sealed class HttpRouter
{
    private readonly Dictionary<string, HttpRouteNode> _methods = new(StringComparer.Ordinal);

    internal HttpRouter(
        IReadOnlyList<HttpRouteDefinition> definitions,
        Func<HttpContext, WorldHttpHandler, ValueTask<HttpResult>> enqueueWorld)
    {
        foreach (HttpRouteDefinition definition in definitions)
        {
            if (!_methods.TryGetValue(definition.Method, out HttpRouteNode? root))
            {
                root = new HttpRouteNode();
                _methods.Add(definition.Method, root);
            }

            HttpNext terminal = definition.Handler is not null
                ? new HttpNext(definition.Handler)
                : context => enqueueWorld(context, definition.WorldHandler!);
            HttpNext pipeline = BuildPipeline(terminal, definition.CollectMiddleware());
            var endpoint = new HttpRouteEndpoint(definition, pipeline);
            Insert(root, definition.Pattern, endpoint);
        }
    }

    internal bool TryMatch(
        string method,
        string path,
        out HttpRouteEndpoint? endpoint,
        out IReadOnlyDictionary<string, string> routeValues)
    {
        endpoint = null;
        routeValues = HttpRouteMatch.EmptyValues;
        if (!_methods.TryGetValue(method, out HttpRouteNode? root))
            return false;

        string normalizedPath = HttpRoutePattern.NormalizeRequestPath(path);
        string[] segments = normalizedPath == "/"
            ? Array.Empty<string>()
            : normalizedPath[1..].Split('/').Select(HttpRoutePattern.DecodeSegment).ToArray();
        var captures = new List<string>();
        if (!TryMatch(root, segments, 0, captures, out endpoint) || endpoint is null)
            return false;

        var values = new Dictionary<string, string>(StringComparer.Ordinal);
        int captureIndex = 0;
        foreach (HttpRouteSegment segment in endpoint.Definition.Pattern.Segments)
        {
            if (segment.Kind != HttpRouteSegmentKind.Literal)
                values.Add(segment.Value, captures[captureIndex++]);
        }
        routeValues = new ReadOnlyDictionary<string, string>(values);
        return true;
    }

    internal IReadOnlyList<string> AllowedMethods(string path)
    {
        var methods = new List<string>();
        foreach ((string method, HttpRouteNode root) in _methods)
        {
            string normalizedPath = HttpRoutePattern.NormalizeRequestPath(path);
            string[] segments = normalizedPath == "/"
                ? Array.Empty<string>()
                : normalizedPath[1..].Split('/').Select(HttpRoutePattern.DecodeSegment).ToArray();
            if (TryMatch(root, segments, 0, new List<string>(), out _))
                methods.Add(method);
        }
        methods.Sort(StringComparer.Ordinal);
        return methods.AsReadOnly();
    }

    private static HttpNext BuildPipeline(HttpNext terminal, IReadOnlyList<HttpMiddleware> middleware)
    {
        HttpNext next = terminal;
        for (int index = middleware.Count - 1; index >= 0; index--)
        {
            HttpMiddleware current = middleware[index];
            HttpNext downstream = next;
            next = context => current(context, downstream);
        }
        return next;
    }

    private static void Insert(HttpRouteNode root, HttpRoutePattern pattern, HttpRouteEndpoint endpoint)
    {
        HttpRouteNode node = root;
        foreach (HttpRouteSegment segment in pattern.Segments)
        {
            switch (segment.Kind)
            {
                case HttpRouteSegmentKind.Literal:
                    if (!node.Literals.TryGetValue(segment.Value, out HttpRouteNode? literal))
                    {
                        literal = new HttpRouteNode();
                        node.Literals.Add(segment.Value, literal);
                    }
                    node = literal;
                    break;
                case HttpRouteSegmentKind.Parameter:
                    node.Parameter ??= new HttpRouteNode();
                    node = node.Parameter;
                    break;
                case HttpRouteSegmentKind.CatchAll:
                    node.CatchAll ??= new HttpRouteNode();
                    node = node.CatchAll;
                    break;
                default:
                    throw new InvalidOperationException("Unknown HTTP route segment kind.");
            }
        }

        if (node.Endpoint is not null)
        {
            throw new InvalidOperationException(
                $"HTTP route {endpoint.Definition.Method} {endpoint.Definition.Pattern.Template} " +
                "conflicts with an existing route pattern.");
        }
        node.Endpoint = endpoint;
    }

    private static bool TryMatch(
        HttpRouteNode node,
        IReadOnlyList<string> segments,
        int index,
        List<string> captures,
        out HttpRouteEndpoint? endpoint)
    {
        if (index == segments.Count)
        {
            if (node.Endpoint is not null)
            {
                endpoint = node.Endpoint;
                return true;
            }
            if (node.CatchAll?.Endpoint is not null)
            {
                captures.Add("");
                endpoint = node.CatchAll.Endpoint;
                return true;
            }
            endpoint = null;
            return false;
        }

        string segment = segments[index];
        if (node.Literals.TryGetValue(segment, out HttpRouteNode? literal)
            && TryMatch(literal, segments, index + 1, captures, out endpoint))
        {
            return true;
        }

        if (node.Parameter is not null)
        {
            captures.Add(segment);
            if (TryMatch(node.Parameter, segments, index + 1, captures, out endpoint))
                return true;
            captures.RemoveAt(captures.Count - 1);
        }

        if (node.CatchAll?.Endpoint is not null)
        {
            captures.Add(string.Join('/', segments.Skip(index)));
            endpoint = node.CatchAll.Endpoint;
            return true;
        }

        endpoint = null;
        return false;
    }
}

internal sealed class HttpRouteNode
{
    internal Dictionary<string, HttpRouteNode> Literals { get; } = new(StringComparer.Ordinal);
    internal HttpRouteNode? Parameter { get; set; }
    internal HttpRouteNode? CatchAll { get; set; }
    internal HttpRouteEndpoint? Endpoint { get; set; }
}

internal sealed class HttpRouteEndpoint
{
    internal HttpRouteEndpoint(HttpRouteDefinition definition, HttpNext pipeline)
    {
        Definition = definition;
        Pipeline = pipeline;
    }

    internal HttpRouteDefinition Definition { get; }
    internal HttpNext Pipeline { get; }
}

internal static class HttpRouteMatch
{
    internal static readonly IReadOnlyDictionary<string, string> EmptyValues =
        new ReadOnlyDictionary<string, string>(new Dictionary<string, string>());
}
#endif
