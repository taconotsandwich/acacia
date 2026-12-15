#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal readonly record struct HttpBackendResponse(
    int StatusCode,
    ReadOnlyMemory<byte> Body,
    IReadOnlyDictionary<string, IReadOnlyList<string>> Headers
)
{
    internal static HttpBackendResponse FromResult(HttpResult result)
    {
        return new HttpBackendResponse(result.StatusCode, result.Body, result.Headers);
    }
}
#endif
