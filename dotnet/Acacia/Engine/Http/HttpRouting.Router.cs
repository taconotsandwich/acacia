#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Collections.ObjectModel;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine.Http;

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
