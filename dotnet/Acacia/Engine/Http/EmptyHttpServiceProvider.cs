#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal sealed class EmptyHttpServiceProvider : IServiceProvider
{
    internal static readonly EmptyHttpServiceProvider Instance = new();

    private EmptyHttpServiceProvider()
    {
    }

    public object? GetService(Type serviceType)
    {
        ArgumentNullException.ThrowIfNull(serviceType);
        return null;
    }
}
#endif
