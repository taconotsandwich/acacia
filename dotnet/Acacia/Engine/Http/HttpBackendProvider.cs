#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal static class HttpBackendProvider
{
    private static readonly object Sync = new();
    private static Func<IHttpServerBackend>? _factory;
    private static bool _nativeInstalled;

    internal static void InstallNative()
    {
        lock (Sync)
        {
            if (_nativeInstalled)
                return;
            if (_factory is not null)
                throw new InvalidOperationException("An HTTP server backend is already installed.");
            _factory = static () => new NativeHttpServerBackend();
            _nativeInstalled = true;
        }
    }

    internal static IHttpServerBackend Create()
    {
        Func<IHttpServerBackend>? factory;
        lock (Sync)
            factory = _factory;
        return factory is null ? new MissingHttpServerBackend() : factory();
    }
}
#endif
