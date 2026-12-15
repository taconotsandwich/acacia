#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal sealed class HttpRouteNode
{
    internal Dictionary<string, HttpRouteNode> Literals { get; } = new(StringComparer.Ordinal);
    internal HttpRouteNode? Parameter { get; set; }
    internal HttpRouteNode? CatchAll { get; set; }
    internal HttpRouteEndpoint? Endpoint { get; set; }
}
#endif
