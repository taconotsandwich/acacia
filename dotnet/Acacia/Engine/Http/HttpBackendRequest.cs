#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Collections.ObjectModel;

namespace Acacia.Engine.Http;

internal sealed record HttpBackendRequest(
    string Method,
    HttpBackendExecution Execution,
    string Path,
    string QueryString,
    IReadOnlyDictionary<string, IReadOnlyList<string>> Headers,
    ReadOnlyMemory<byte> Body,
    string? RemoteAddress = null,
    ulong RemainingTimeoutMilliseconds = ulong.MaxValue
)
{
    internal static HttpBackendRequest Create(
        string method,
        string path,
        ReadOnlyMemory<byte> body = default,
        string queryString = "",
        IReadOnlyDictionary<string, IReadOnlyList<string>>? headers = null,
        string? remoteAddress = null,
        HttpBackendExecution execution = HttpBackendExecution.Service,
        ulong remainingTimeoutMilliseconds = ulong.MaxValue
    )
    {
        return new HttpBackendRequest(
            method,
            execution,
            path,
            queryString,
            headers ?? EmptyHeaders,
            body,
            remoteAddress,
            remainingTimeoutMilliseconds
        );
    }

    private static readonly IReadOnlyDictionary<string, IReadOnlyList<string>> EmptyHeaders = new ReadOnlyDictionary<
        string,
        IReadOnlyList<string>
    >(new Dictionary<string, IReadOnlyList<string>>());
}
#endif
