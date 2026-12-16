#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

public sealed record HttpServerStatus(
    HttpServerState State,
    HttpServerBinding? Binding,
    bool Ready,
    ulong Generation,
    string? Error
);
#endif
