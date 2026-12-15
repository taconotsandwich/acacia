#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

public enum HttpServerState : byte
{
    Stopped,
    Starting,
    Running,
    Stopping,
    Faulted,
}
#endif
