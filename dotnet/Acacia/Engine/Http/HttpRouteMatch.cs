#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Collections.ObjectModel;

namespace Acacia.Engine.Http;

internal static class HttpRouteMatch
{
    internal static readonly IReadOnlyDictionary<string, string> EmptyValues = new ReadOnlyDictionary<string, string>(
        new Dictionary<string, string>()
    );
}
#endif
