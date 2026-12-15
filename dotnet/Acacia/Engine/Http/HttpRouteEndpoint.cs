#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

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
#endif
