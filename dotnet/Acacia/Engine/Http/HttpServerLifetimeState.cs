#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal enum HttpServerLifetimeState : byte
{
    Active,
    DisposeRequested,
    Disposed,
}
#endif
