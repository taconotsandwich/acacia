#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Collections.ObjectModel;

namespace Acacia.Engine.Http;

internal sealed class HttpRouter
{
    private readonly Dictionary<string, HttpRouteNode> _methods = new(StringComparer.Ordinal);

    internal HttpRouter(
        IReadOnlyList<HttpRouteDefinition> definitions,
        Func<HttpContext, WorldHttpHandler, ValueTask<HttpResult>> enqueueWorld
    )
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
        out IReadOnlyDictionary<string, string> routeValues
    )
    {
        endpoint = null;
        routeValues = HttpRouteMatch.EmptyValues;
        if (!_methods.TryGetValue(method, out HttpRouteNode? root))
            return false;

        string normalizedPath = HttpRoutePattern.NormalizeRequestPath(path);
        string[] segments =
            normalizedPath == "/"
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
            string[] segments =
                normalizedPath == "/"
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
                $"HTTP route {endpoint.Definition.Method} {endpoint.Definition.Pattern.Template} "
                    + "conflicts with an existing route pattern."
            );
        }
        node.Endpoint = endpoint;
    }

    private static bool TryMatch(
        HttpRouteNode node,
        IReadOnlyList<string> segments,
        int index,
        List<string> captures,
        out HttpRouteEndpoint? endpoint
    )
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
        if (
            node.Literals.TryGetValue(segment, out HttpRouteNode? literal)
            && TryMatch(literal, segments, index + 1, captures, out endpoint)
        )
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
#endif
