#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal static class HttpBackendProvider
{
    private static readonly object s_sync = new();
    private static Func<IHttpServerBackend>? s_factory;
    private static bool s_nativeInstalled;

    internal static void InstallNative()
    {
        lock (s_sync)
        {
            if (s_nativeInstalled)
                return;
            if (s_factory is not null)
                throw new InvalidOperationException("An HTTP server backend is already installed.");
            s_factory = static () => new NativeHttpServerBackend();
            s_nativeInstalled = true;
        }
    }

    internal static IHttpServerBackend Create()
    {
        Func<IHttpServerBackend>? factory;
        lock (s_sync)
            factory = s_factory;
        return factory is null ? new MissingHttpServerBackend() : factory();
    }
}
#endif
