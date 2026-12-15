#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.ComponentModel;

namespace Acacia.Engine.Http;

public static class ServerHttpRuntimeBootstrap
{
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void Initialize()
    {
        HttpBackendProvider.InstallNative();
    }
}
#endif
